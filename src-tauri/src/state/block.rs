//! Doing the same to many files at once: see [`crate::block`].

use super::{file_name, push_capped, AppState};
use crate::block::names::{choose, Group, Naming};
use crate::block::{run, settle, Cause, Failure, Ledger, Reverted, Settled, Watcher};
use crate::media::{group_paths, is_media_path};
use crate::models::{
    ActionResult, MediaItem, PathPair, SessionStats, SortMode, UndoAction, UndoStatKind,
};
use crate::path_util::{resolve_dest_dir, validate_rel_folder};
use crate::storage::{
    is_inside, to_absolute, to_relative, Folder, Storage, WorkspaceId, CLOSED_SESSION_CORRUPT,
    SAVE_FAILED,
};
use crate::undo::pending;
use serde::{Deserialize, Serialize};
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError};

/// How many files that did not go back a message names.
const NAMED: usize = 5;
const POSTPONED: &str = "bulk.postponed";
const PUT_BACK: &str = "bulk.putBack";

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BlockAction {
    Move {
        folder: String,
    },
    Trash,
    /// `trip` gives `trip_001`, `trip_002`... each one in its folder.
    Rename {
        base: String,
        start: u32,
    },
}

#[derive(Debug, Clone, Deserialize)]
pub struct BlockRequest {
    /// The `id` of each item, in the order of the numbers.
    pub files: Vec<String>,
    pub action: BlockAction,
}

/// What a request would do. Nothing is reserved: `signature` tells whether it
/// is still the same when the user accepts.
#[derive(Debug, Clone, Serialize)]
pub struct BlockPreview {
    /// How many items would change.
    pub count: usize,
    pub names: Vec<NameChange>,
    /// Files of other programs that go with them.
    pub sidecars: usize,
    /// How many get a number because their name, or their number, is taken.
    pub renamed: usize,
    /// Already in that folder, or with that name.
    pub unchanged: usize,
    /// Jobs are using these.
    pub in_use: Vec<UsedFile>,
    pub signature: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct NameChange {
    pub id: String,
    pub from: String,
    pub to: String,
    /// The `id` that it will have.
    pub to_id: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct UsedFile {
    pub id: String,
    pub name: String,
}

struct Prepared {
    items: Vec<MediaItem>,
    groups: Vec<Group>,
    /// Relative to the album, where they go.
    folder: Option<String>,
}

impl Prepared {
    fn moves(&self) -> Vec<PathPair> {
        let moves = self.groups.iter().flat_map(|group| group.moves.iter());
        moves.cloned().collect()
    }

    fn signature(&self) -> String {
        let mut hasher = DefaultHasher::new();
        for pair in self.groups.iter().flat_map(|group| &group.moves) {
            (&pair.from, &pair.to).hash(&mut hasher);
        }
        format!("{:016x}", hasher.finish())
    }

    fn changed(&self) -> impl Iterator<Item = (&MediaItem, &Group)> {
        let all = self.items.iter().zip(&self.groups);
        all.filter(|(_, group)| !group.moves.is_empty())
    }
}

impl AppState {
    pub fn preview_block(&self, request: &BlockRequest) -> Result<BlockPreview, String> {
        let prepared = self.prepare_block(request)?;
        let paths: Vec<(usize, &str)> = prepared
            .groups
            .iter()
            .enumerate()
            .flat_map(|(index, group)| group.moves.iter().map(move |pair| (index, &*pair.from)))
            .collect();
        let files: Vec<&str> = paths.iter().map(|(_, path)| *path).collect();
        let mut used: Vec<usize> = self.locks.in_use_among(&files);
        used.iter_mut().for_each(|index| *index = paths[*index].0);
        used.dedup();
        let changed: Vec<_> = prepared.changed().collect();
        Ok(BlockPreview {
            count: changed.len(),
            names: changed
                .iter()
                .map(|(item, group)| {
                    // Of a Live Photo, its video may be the only one to change.
                    let shown = group.moves.iter().find(|pair| pair.from == item.id);
                    let to_id = shown.map_or(&item.id, |pair| &pair.to);
                    NameChange {
                        id: item.id.clone(),
                        from: item.file_name.clone(),
                        to: file_name(Path::new(to_id)),
                        to_id: to_id.clone(),
                    }
                })
                .collect(),
            sidecars: changed
                .iter()
                .map(|(_, group)| group.moves.len().saturating_sub(group.media))
                .sum(),
            renamed: changed.iter().filter(|(_, group)| group.is_renamed).count(),
            unchanged: prepared.items.len() - changed.len(),
            in_use: used
                .into_iter()
                .map(|index| &prepared.items[index])
                .map(|item| UsedFile {
                    id: item.id.clone(),
                    name: item.file_name.clone(),
                })
                .collect(),
            signature: prepared.signature(),
        })
    }

    fn prepare_block(&self, request: &BlockRequest) -> Result<Prepared, String> {
        let root = self.folder_path.clone().ok_or("No folder open")?;
        let by_id: HashMap<&str, &MediaItem> = self
            .items
            .iter()
            .map(|item| (item.id.as_str(), item))
            .collect();
        let mut seen = HashSet::new();
        let items = request
            .files
            .iter()
            .filter(|id| seen.insert(id.as_str()))
            .map(|id| by_id.get(id.as_str()).copied())
            .collect::<Option<Vec<_>>>()
            // The window has an older list.
            .ok_or("bulk.changed")?;
        let (groups, folder) = match &request.action {
            BlockAction::Move { folder } => {
                let rel = validate_rel_folder(&root, folder)?;
                let target = resolve_dest_dir(&root, &rel)?;
                (choose(&items, Naming::KeepIn(&target))?, Some(rel))
            }
            BlockAction::Trash => (
                choose(&items, Naming::KeepIn(&root.join("_deleted")))?,
                None,
            ),
            BlockAction::Rename { base, start } => (
                choose(
                    &items,
                    Naming::Count {
                        base,
                        start: *start,
                    },
                )?,
                None,
            ),
        };
        Ok(Prepared {
            items: items.into_iter().cloned().collect(),
            groups,
            folder,
        })
    }

    /// All or nothing. `signature` is the one of the preview that the user
    /// accepted, if there was one.
    pub fn run_block(
        &mut self,
        request: &BlockRequest,
        signature: Option<&str>,
        watch: Watcher,
    ) -> Result<ActionResult, String> {
        if let Err(key) = self.settle_block() {
            return Ok(self.fail(&key));
        }
        let prepared = match self.prepare_block(request) {
            Ok(prepared) => prepared,
            Err(key) => return Ok(self.fail(&key)),
        };
        if signature.is_some_and(|signature| signature != prepared.signature()) {
            return Ok(self.fail("bulk.changed"));
        }
        let moves = prepared.moves();
        if moves.is_empty() {
            return Ok(self.fail("bulk.nothing"));
        }
        let touched: Vec<&String> = moves
            .iter()
            .flat_map(|pair| [&pair.from, &pair.to])
            .collect();
        let _claim = match self.locks.claim(&[], &touched) {
            Ok(claim) => claim,
            Err(used) => return Ok(self.in_use(&used)),
        };

        let storage = Arc::clone(&self.storage);
        let _turn = storage
            .blocks
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let ledger = self.ledger()?;
        let id = new_id();
        let stat_kind = match &request.action {
            BlockAction::Move { .. } => UndoStatKind::Moved,
            BlockAction::Trash => UndoStatKind::Trashed,
            BlockAction::Rename { .. } => UndoStatKind::Renamed,
        };
        let created = match run(&ledger, &id, &moves, watch) {
            Ok(created) => created,
            Err(failure) => return Ok(self.block_failed(&ledger, &id, failure, stat_kind)),
        };

        let count = prepared.changed().count();
        self.push_undo(UndoAction::Block {
            focus_paths: self.focus_within(&prepared),
            processed: self.processed_among(&moves),
            moves: moves.iter().map(reversed).collect(),
            stat_kind,
            count: count as u32,
            created: texts(&created),
        });
        if let Some(stat) = stat_of(&mut self.stats, stat_kind) {
            *stat += count as u32;
        }
        for pair in &moves {
            self.processed_paths.remove(&pair.from);
        }
        for pair in &moves {
            self.processed_paths.insert(pair.to.clone());
        }
        if stat_kind == UndoStatKind::Renamed {
            self.rename_in_queue(&moves);
        } else {
            self.take_out_of_queue(&prepared);
        }
        if let Some(folder) = &prepared.folder {
            self.remember_folder(folder);
        }
        self.mark_subfolders_dirty();
        self.finish_block(&ledger, id);
        self.move_edits(&moves);

        let mut args = vec![("count", count.to_string())];
        let key = match (&request.action, &prepared.folder) {
            (BlockAction::Rename { .. }, _) => {
                one_or_many(count, "bulk.renamedOne", "bulk.renamed")
            }
            (_, Some(folder)) => {
                args.push(("folder", folder.clone()));
                one_or_many(count, "bulk.movedOne", "bulk.moved")
            }
            _ => one_or_many(count, "bulk.trashedOne", "bulk.trashed"),
        };
        let mut result = self.ok_with(key, args);
        let got_another_name = prepared.changed().any(|(_, group)| group.is_renamed);
        if got_another_name && stat_kind == UndoStatKind::Moved {
            result.notes.push("bulk.someRenamed".into());
        }
        Ok(result)
    }

    /// Undoes the last action, which is a block. Any earlier one that was cut
    /// short is already settled.
    pub(super) fn undo_block(&mut self, watch: Watcher) -> Result<ActionResult, String> {
        let Some(UndoAction::Block {
            moves,
            focus_paths,
            stat_kind,
            count,
            processed,
            created,
        }) = self.undo_stack.last().cloned()
        else {
            return Ok(self.fail("bulk.nothing"));
        };
        let touched: Vec<&String> = moves
            .iter()
            .flat_map(|pair| [&pair.from, &pair.to])
            .collect();
        let _claim = match self.locks.claim(&[], &touched) {
            Ok(claim) => claim,
            Err(used) => return Ok(self.in_use(&used)),
        };
        let remaining = pending_in_block(&moves);
        if !remaining.is_empty() && self.are_gone(moves.iter().map(|pair| pair.from.as_str())) {
            self.undo_stack.pop();
            self.save();
            return Ok(self.fail("action.undoGone"));
        }

        let storage = Arc::clone(&self.storage);
        let _turn = storage
            .blocks
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let ledger = self.ledger()?;
        let id = new_id();
        match run(&ledger, &id, &remaining, watch) {
            Ok(_) => {}
            Err(Failure { cause, reverted }) if reverted == Reverted::default() => {
                return Ok(match cause {
                    Cause::Taken(path) => {
                        let args = vec![("name", file_name(&path))];
                        self.result(false, "action.undoBlocked", args)
                    }
                    Cause::Missing(path) => {
                        let args = vec![("name", file_name(&path))];
                        self.result(false, "action.undoMissing", args)
                    }
                    cause => self.explain(&cause),
                });
            }
            Err(failure) => {
                return Ok(self.block_failed(&ledger, &id, failure, UndoStatKind::None))
            }
        }

        self.undo_stack.pop();
        for folder in created.iter().rev() {
            // Refuses when something is inside.
            let _ = std::fs::remove_dir(folder);
        }
        if let Some(stat) = stat_of(&mut self.stats, stat_kind) {
            *stat = stat.saturating_sub(count);
        }
        for pair in &moves {
            self.unmark_path(&pair.from);
        }
        for pair in &moves {
            self.unmark_path(&pair.to);
        }
        self.mark_paths_processed(&processed);
        if remaining.len() < moves.len() {
            // Some were put back by hand and can have more than one name.
            self.rescan_preserving_position(&focus_paths);
        } else if stat_kind == UndoStatKind::Renamed {
            self.rename_in_queue(&moves);
        } else {
            self.put_back_in_queue(&moves);
        }
        self.focus_after_undo(&focus_paths);
        self.mark_subfolders_dirty();
        self.finish_block(&ledger, id);
        self.move_edits(&moves);
        let key = one_or_many(count as usize, "bulk.undoneOne", "bulk.undone");
        Ok(self.ok_with(key, vec![("count", count.to_string())]))
    }

    /// Reverts what an earlier block left halfway, such as when its disk went
    /// away. An error is a message: nothing else can be moved until then.
    /// Returns whether files went back.
    pub(super) fn settle_block(&mut self) -> Result<bool, String> {
        let Ok(ledger) = self.ledger() else {
            return Ok(false);
        };
        if !ledger.is_open() {
            return Ok(false);
        }
        // Whether the session knows how it ended is what decides.
        self.storage.flush()?;
        let storage = Arc::clone(&self.storage);
        let _turn = storage
            .blocks
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let settled = settle(&ledger, &self.locks, self.last_block.as_deref())?;
        let Settled::Reverted { id, reverted } = settled else {
            return Ok(false);
        };
        if reverted.is_postponed {
            return Err(POSTPONED.into());
        }
        record_remains(&mut self.undo_stack, &reverted.remains, |path| path.into());
        self.rescan_where_it_is();
        self.finish_block(&ledger, id);
        tell(&self.storage, &reverted, PUT_BACK);
        Ok(true)
    }

    /// [`settle_block`](Self::settle_block) for actions on the file on screen,
    /// which may be another one once files went back: the user has to look.
    pub(crate) fn settle_first(&mut self) -> Result<(), String> {
        match self.settle_block()? {
            true => Err(PUT_BACK.into()),
            false => Ok(()),
        }
    }

    /// The same for jobs, whose files can be in albums that are not open.
    pub fn settle_before_using<P: AsRef<Path>>(&mut self, files: &[P]) -> Result<(), String> {
        for workspace in self.storage.workspaces()? {
            let has_files = files.iter().any(|file| {
                is_inside(Path::new(&workspace.path), &file.as_ref().to_string_lossy())
            });
            if !has_files || !self.storage.block_file(&workspace.id).exists() {
                continue;
            }
            if self.workspace_id.as_ref() == Some(&workspace.id) {
                self.settle_first()?;
                continue;
            }
            let folder = Folder::probe(Path::new(&workspace.path))?;
            if settle_before_opening(&self.storage, &self.locks, &workspace.id, &folder)? {
                return Err(PUT_BACK.into());
            }
        }
        Ok(())
    }

    fn ledger(&self) -> Result<Ledger, String> {
        let id = self.workspace_id.as_ref().ok_or("No folder open")?;
        let folder = self.folder_path.as_ref().ok_or("No folder open")?;
        Ok(Ledger::new(&self.storage, id, folder))
    }

    /// The note goes once the session is on disk. If that fails it stays, and
    /// closing the app before saving works again reverts the block: the files
    /// and the history always say the same.
    fn finish_block(&mut self, ledger: &Ledger, id: String) {
        self.last_block = Some(id);
        if self.save() {
            ledger.forget();
        }
    }

    /// Nothing was done, or what could not be reverted is in the history.
    fn block_failed(
        &mut self,
        ledger: &Ledger,
        id: &str,
        Failure { cause, reverted }: Failure,
        kind: UndoStatKind,
    ) -> ActionResult {
        if reverted == Reverted::default() {
            return self.explain(&cause);
        }
        if reverted.is_postponed {
            return self.fail(POSTPONED);
        }
        if kind == UndoStatKind::None {
            // Undoing: the entry is still there and says where they were.
            self.follow_remains(&reverted.remains);
        } else {
            record_remains(&mut self.undo_stack, &reverted.remains, |path| path.into());
        }
        self.rescan_where_it_is();
        self.finish_block(ledger, id.to_string());
        let (key, args) = describe(&reverted);
        self.result(false, key, args)
    }

    /// The files that an undo left somewhere else.
    fn follow_remains(&mut self, remains: &[(PathBuf, PathBuf)]) {
        let Some(action) = self.undo_stack.last_mut() else {
            return;
        };
        for pair in action.moves_mut() {
            let now = remains
                .iter()
                .find(|(_, was)| *was == Path::new(&pair.from));
            if let Some((now, _)) = now {
                pair.from = now.to_string_lossy().into_owned();
            }
        }
    }

    fn explain(&mut self, cause: &Cause) -> ActionResult {
        let name = |path: &PathBuf| vec![("name", file_name(path))];
        let (key, args) = match cause {
            Cause::Cancelled => ("bulk.cancelled", Vec::new()),
            Cause::NoSpace => ("bulk.noSpace", Vec::new()),
            Cause::NotSaved => ("bulk.notSaved", Vec::new()),
            Cause::Taken(path) => ("bulk.taken", name(path)),
            Cause::Missing(path) => ("bulk.missing", name(path)),
            Cause::Held(path) => ("bulk.held", name(path)),
            Cause::Denied(path) => ("bulk.denied", name(path)),
            Cause::Failed(path, detail) => (
                "bulk.failed",
                vec![("name", file_name(path)), ("detail", detail.clone())],
            ),
        };
        self.result(false, key, args)
    }

    /// The file on screen, if it is one of the block: undoing goes back to it.
    fn focus_within(&self, prepared: &Prepared) -> Vec<String> {
        let current = self.current_item();
        current
            .filter(|current| prepared.changed().any(|(item, _)| item.id == current.id))
            .map(|current| current.paths.clone())
            .unwrap_or_default()
    }

    fn processed_among(&self, moves: &[PathPair]) -> Vec<String> {
        moves
            .iter()
            .map(|pair| &pair.from)
            .filter(|path| self.processed_paths.contains(*path))
            .cloned()
            .collect()
    }

    fn take_out_of_queue(&mut self, prepared: &Prepared) {
        let gone: HashSet<&str> = prepared
            .changed()
            .map(|(item, _)| item.id.as_str())
            .collect();
        let is_current_gone = self
            .current_item()
            .is_some_and(|item| gone.contains(item.id.as_str()));
        let ahead = self.items.iter().take(self.current_index);
        let before = ahead
            .filter(|item| !gone.contains(item.id.as_str()))
            .count();
        self.items.retain(|item| !gone.contains(item.id.as_str()));
        self.current_index = before;
        if is_current_gone || self.items.is_empty() {
            self.advance_after_processing(before, false);
        } else if self.pending_items() == 0 {
            self.session_complete = true;
        }
    }

    /// `moves` can be a chain, so no name is given before they are all taken.
    fn rename_in_queue(&mut self, moves: &[PathPair]) {
        let names: HashMap<&str, &str> = moves
            .iter()
            .map(|pair| (pair.from.as_str(), pair.to.as_str()))
            .collect();
        // Undoing gets them the other way round.
        let current = self.current_item().map(|item| item.id.clone());
        let mut renamed = Vec::new();
        for (index, item) in self.items.iter().enumerate() {
            if item
                .paths
                .iter()
                .any(|path| names.contains_key(path.as_str()))
            {
                let new = |path: &String| {
                    names
                        .get(path.as_str())
                        .map_or(path.clone(), |to| (*to).into())
                };
                let paths: Vec<String> = item.paths.iter().map(new).collect();
                renamed.push((index, item.id.clone(), paths));
            }
        }
        let waiting = |index: usize| format!("\0{index}");
        for (index, old, _) in &renamed {
            self.follow_rename(old, &waiting(*index));
        }
        let mut now = current.clone();
        let mut advances = false;
        for (index, old, paths) in renamed {
            self.follow_rename(&waiting(index), &paths[0]);
            if current.as_ref() == Some(&old) {
                now = Some(paths[0].clone());
                advances = true;
            }
            self.items[index].set_paths(paths);
        }
        if self.sort_mode == SortMode::FileName {
            self.queue_order.arrange(&mut self.items, self.sort_mode);
        }
        let found = self
            .items
            .iter()
            .position(|item| Some(&item.id) == now.as_ref());
        self.current_index = found.unwrap_or(self.current_index);
        let is_done = |item: &MediaItem| self.is_item_processed(item);
        if advances && self.current_item().is_some_and(is_done) {
            self.advance_after_processing(self.current_index, true);
        } else if self.pending_items() == 0 {
            self.session_complete = true;
        }
    }

    fn put_back_in_queue(&mut self, moves: &[PathPair]) {
        let current = self.current_item().map(|item| item.id.clone());
        // With the subfolders in the queue, they can be in it where they were.
        let left: HashSet<&str> = moves.iter().map(|pair| pair.from.as_str()).collect();
        self.items
            .retain(|item| !item.paths.iter().any(|path| left.contains(path.as_str())));
        let known: HashSet<String> = self
            .items
            .iter()
            .flat_map(|item| item.paths.clone())
            .collect();
        let back = moves
            .iter()
            .map(|pair| PathBuf::from(&pair.to))
            .filter(|path| is_media_path(path) && !known.contains(&*path.to_string_lossy()));
        let mut items = group_paths(back);
        self.known.apply_to(&mut items);
        self.items.extend(items);
        self.queue_order.arrange(&mut self.items, self.sort_mode);
        self.current_index = current
            .and_then(|id| self.items.iter().position(|item| item.id == id))
            .unwrap_or_else(|| self.current_index.min(self.items.len().saturating_sub(1)));
    }

    fn focus_after_undo(&mut self, focus_paths: &[String]) {
        let was_complete = self.session_complete;
        self.session_complete = self.pending_items() == 0;
        if let Some(index) = self.find_item_index_by_paths(focus_paths, &self.items) {
            self.current_index = index;
        } else if was_complete && !self.session_complete {
            self.advance_after_processing(0, false);
        }
    }

    /// The cuts that were not exported. They are also found without this,
    /// because they say which version of a video they are for.
    fn move_edits(&self, moves: &[PathPair]) {
        let moves: Vec<(PathBuf, PathBuf)> = moves
            .iter()
            .map(|pair| (PathBuf::from(&pair.from), PathBuf::from(&pair.to)))
            .collect();
        self.storage.move_edits(&moves);
    }
}

/// Before an album is read: reverts the block that was cut short in it, and
/// writes down in its session what could not be reverted. Returns whether files
/// went back.
pub(crate) fn settle_before_opening(
    storage: &Arc<Storage>,
    locks: &crate::file_locks::FileLocks,
    id: &WorkspaceId,
    folder: &Folder,
) -> Result<bool, String> {
    let _turn = storage
        .blocks
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let ledger = Ledger::new(storage, id, &folder.path);
    let last_block = storage.last_block(id)?;
    let Settled::Reverted {
        id: block,
        reverted,
    } = settle(&ledger, locks, last_block.as_deref())?
    else {
        return Ok(false);
    };
    if reverted.is_postponed {
        storage.notices.add(POSTPONED, &[]);
        return Ok(false);
    }
    // In the terms of the session, which can still say an older place.
    let place = |root: &str, path: &str| {
        let relative = to_relative(&folder.path.to_string_lossy(), path);
        relative.map_or(path.into(), |path| to_absolute(Path::new(root), &path))
    };
    let recorded = storage.change_session(id, |session| {
        let root = session.folder_path.clone();
        record_remains(&mut session.undo_stack, &reverted.remains, |path| {
            place(&root, path)
        });
        session.last_block = Some(block);
    });
    match recorded {
        Ok(()) => {
            ledger.forget();
        }
        // With no history to write it in, the user is told all the same.
        Err(error) if reverted.remains.is_empty() || error == CLOSED_SESSION_CORRUPT => {
            ledger.forget();
        }
        Err(_) => return Err(SAVE_FAILED.into()),
    }
    tell(storage, &reverted, "storage.blockReverted");
    Ok(true)
}

/// `all_back` is what to say when there is nothing else to say.
fn tell(storage: &Storage, reverted: &Reverted, all_back: &str) {
    if reverted.remains.is_empty() && reverted.lost.is_empty() {
        storage.notices.add(all_back, &[]);
    } else {
        let (key, args) = describe(reverted);
        storage.notices.add(key, &args);
    }
}

/// Which files did not go back, and where they are.
fn describe(reverted: &Reverted) -> (&'static str, Vec<(&'static str, String)>) {
    for (now, was) in &reverted.remains {
        eprintln!("[QMO] {} is now at {}", was.display(), now.display());
    }
    let (key, files): (_, Vec<String>) = if reverted.remains.is_empty() {
        let lost = reverted.lost.iter().map(|path| file_name(path));
        ("bulk.lost", lost.collect())
    } else {
        let place = |(now, was): &(PathBuf, PathBuf)| {
            let folder = now.parent().map(file_name).unwrap_or_default();
            format!("{} → {folder}/{}", file_name(was), file_name(now))
        };
        ("bulk.partly", reverted.remains.iter().map(place).collect())
    };
    let mut named = files[..files.len().min(NAMED)].join(", ");
    if files.len() > NAMED {
        named.push_str(", …");
    }
    (
        key,
        vec![("count", files.len().to_string()), ("files", named)],
    )
}

/// What did not go back can still be undone later.
fn record_remains(
    stack: &mut Vec<UndoAction>,
    remains: &[(PathBuf, PathBuf)],
    place: impl Fn(&str) -> String,
) {
    if remains.is_empty() {
        return;
    }
    let moves = remains
        .iter()
        .map(|(now, was)| PathPair {
            from: place(&now.to_string_lossy()),
            to: place(&was.to_string_lossy()),
        })
        .collect();
    push_capped(
        stack,
        UndoAction::Block {
            moves,
            focus_paths: Vec::new(),
            stat_kind: UndoStatKind::None,
            count: remains.len() as u32,
            processed: Vec::new(),
            created: Vec::new(),
        },
    );
}

/// What is left to do. In a chain, what is in the place of a file can be
/// another one of the block, so only one whose place nobody leaves counts as
/// already back.
fn pending_in_block(moves: &[PathPair]) -> Vec<PathPair> {
    let leaving: HashSet<String> = moves
        .iter()
        .map(|pair| crate::block::key(Path::new(&pair.from)))
        .collect();
    let (chained, plain): (Vec<PathPair>, Vec<PathPair>) = moves
        .iter()
        .cloned()
        .partition(|pair| leaving.contains(&crate::block::key(Path::new(&pair.to))));
    let mut remaining = pending(&plain, &[]);
    remaining.extend(chained);
    remaining
}

fn one_or_many(count: usize, one: &'static str, many: &'static str) -> &'static str {
    if count == 1 {
        one
    } else {
        many
    }
}

fn reversed(pair: &PathPair) -> PathPair {
    PathPair {
        from: pair.to.clone(),
        to: pair.from.clone(),
    }
}

fn stat_of(stats: &mut SessionStats, kind: UndoStatKind) -> Option<&mut u32> {
    match kind {
        UndoStatKind::Renamed => Some(&mut stats.renamed),
        UndoStatKind::Trashed => Some(&mut stats.trashed),
        UndoStatKind::Moved => Some(&mut stats.moved),
        UndoStatKind::None => None,
    }
}

fn texts(paths: &[PathBuf]) -> Vec<String> {
    let texts = paths.iter().map(|path| path.to_string_lossy().into_owned());
    texts.collect()
}

fn new_id() -> String {
    static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    format!(
        "{:x}-{:x}-{:x}",
        chrono::Utc::now().timestamp_micros(),
        std::process::id(),
        COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    )
}
