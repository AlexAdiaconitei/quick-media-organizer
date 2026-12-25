use crate::backups;
use crate::batch::{BatchItemState, BatchItemStatus, BatchJobStatus, BatchReplacement};
use crate::block::Watcher;
use crate::cut::{CutReport, CutWarning, Fingerprint};
use crate::details::{AlbumDetails, KnownDetails, Reading};
use crate::file_locks::{FileInUse, FileLocks};
use crate::fs_util::execute_moves;
use crate::media::{
    build_media_item_from_paths, read_album, refresh_item_size, sort_items, Album, OwnFiles, Scope,
};
use crate::models::{
    ActionResult, AppSettings, FrontendState, LayoutMode, MediaItem, PathPair, QueueItems,
    RenameMode, SessionData, SessionStats, SortMode, UndoAction, UndoStatKind,
};
use crate::path_util::{resolve_dest_dir, validate_rel_folder};
use crate::queue_order::{QueueOrder, ResumedAt};
use crate::rename::{
    extensions_for_paths, resolve_group_names, resolve_group_original_names,
    resolve_group_trash_names, sanitize_with_feedback,
};
use crate::storage::json::SCHEMA_VERSION;
use crate::storage::{
    is_inside, rebase, same_path, Folder, Identity, Match, Snapshot, Storage, Workspace,
    WorkspaceId, WorkspaceSummary, UNAVAILABLE,
};
use crate::undo::{are_all_gone, pending, restore, InTheWay, RestoreError, Written};
use crate::workspaces::Request;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub mod block;

const MAX_UNDO: usize = 100;

pub struct AppState {
    /// Every action claims the files it is going to touch. The same ones for
    /// every workspace: a job goes on after its own is closed.
    pub locks: FileLocks,
    pub storage: Arc<Storage>,
    pub workspace_id: Option<WorkspaceId>,
    /// Goes up with every request to open or close, so that a slow one cannot
    /// replace what was asked for later.
    pub(crate) open_requests: u64,
    /// What the last of those requests asked to open.
    pub(crate) opening: Option<Request>,
    folder_identity: Identity,
    pub folder_path: Option<PathBuf>,
    pub items: Vec<MediaItem>,
    pub current_index: usize,
    pub sort_mode: SortMode,
    pub scan_recursive: bool,
    pub rename_mode: RenameMode,
    pub counter_map: HashMap<String, u32>,
    pub undo_stack: Vec<UndoAction>,
    pub recent_folders: Vec<String>,
    pub armed_folder: Option<String>,
    pub stats: SessionStats,
    pub app_settings: AppSettings,
    /// Where the queue was, while its files are out of sight.
    position_without_items: Vec<String>,
    undo_overflow_notified: bool,
    session_complete: bool,
    processed_paths: HashSet<String>,
    transient_session_reset: bool,
    transient_resume_from: Option<usize>,
    transient_subfolder_media: Option<usize>,
    cached_subfolders: Vec<String>,
    subfolders_dirty: bool,
    pub(crate) details: Arc<AlbumDetails>,
    /// Of every file seen since the album was opened, in the queue or not.
    known: KnownDetails,
    /// While it lasts, the queue is sorted without knowing every date.
    reading: Option<Reading>,
    queue_order: QueueOrder,
    /// What the last walk found of the app: see [`crate::backups::recovery`].
    pub(crate) own_files: OwnFiles,
    /// The last one that ended, whatever the way: see [`crate::block`].
    last_block: Option<String>,
}

impl AppState {
    #[cfg(test)]
    pub fn new(app_data_dir: PathBuf) -> Self {
        Self::with_details(app_data_dir, AlbumDetails::default())
    }

    pub fn with_details(app_data_dir: PathBuf, details: AlbumDetails) -> Self {
        let storage = Arc::new(Storage::new(app_data_dir));
        let app_settings = storage.load_settings();
        storage.prepare_registry(app_settings.last_folder_path.as_deref());
        Self::closed(storage, app_settings, Arc::new(details))
    }

    fn closed(
        storage: Arc<Storage>,
        app_settings: AppSettings,
        details: Arc<AlbumDetails>,
    ) -> Self {
        Self {
            locks: FileLocks::default(),
            storage,
            workspace_id: None,
            open_requests: 0,
            opening: None,
            folder_identity: Identity::default(),
            folder_path: None,
            items: Vec::new(),
            current_index: 0,
            sort_mode: SortMode::default(),
            scan_recursive: false,
            rename_mode: RenameMode::default(),
            counter_map: HashMap::new(),
            undo_stack: Vec::new(),
            recent_folders: Vec::new(),
            armed_folder: None,
            stats: SessionStats::default(),
            app_settings,
            position_without_items: Vec::new(),
            undo_overflow_notified: false,
            session_complete: false,
            processed_paths: HashSet::new(),
            transient_session_reset: false,
            transient_resume_from: None,
            transient_subfolder_media: None,
            cached_subfolders: Vec::new(),
            subfolders_dirty: true,
            details,
            known: KnownDetails::default(),
            reading: None,
            queue_order: QueueOrder::default(),
            own_files: OwnFiles::default(),
            last_block: None,
        }
    }

    /// Builds the state of a workspace without touching the one that is open.
    /// `session` already has its paths under `folder`.
    ///
    /// The tree is walked once. The dates of files never opened before are
    /// waited for no longer than `patience`; after that the queue is
    /// provisional until [`Self::settle_queue`].
    pub(crate) fn restore(
        id: WorkspaceId,
        folder: &Folder,
        session: Option<SessionData>,
        storage: Arc<Storage>,
        details: Arc<AlbumDetails>,
        patience: Duration,
    ) -> Result<Self, String> {
        let mut state = Self::closed(storage, AppSettings::default(), details);
        state.workspace_id = Some(id);
        state.folder_identity = folder.identity.clone();
        let folder = folder.path.as_path();
        state.folder_path = Some(folder.to_path_buf());

        let mut saved_paths: Vec<String> = Vec::new();
        let mut saved_index = 0;
        let mut has_old_order = false;
        if let Some(session) = session {
            state.sort_mode = session.sort_mode;
            state.scan_recursive = session.scan_recursive;
            state.rename_mode = session.rename_mode;
            state.counter_map = session.counter_map;
            // Sessions saved before recents were scoped per album could inherit
            // another folder's list; drop them until the user saves here.
            if session.stats.moved > 0 {
                state.recent_folders = session.recent_folders;
            }
            state.armed_folder = session.armed_folder;
            state.undo_stack = session.undo_stack;
            state.stats = session.stats;
            state.processed_paths = session.processed_paths.into_iter().collect();
            saved_index = session.current_index;
            saved_paths = session.current_item_paths;
            has_old_order = session.queue_order.is_none();
            state.queue_order = session.queue_order.unwrap_or_default();
            state.last_block = session.last_block;
        }

        let album = scan_album(
            folder,
            if state.scan_recursive {
                Scope::WithSubfolders
            } else {
                Scope::RootIfAny
            },
        )?;
        state.scan_recursive = album.recursive;
        state.transient_subfolder_media =
            (album.subfolder_media > 0).then_some(album.subfolder_media);
        state.known = state.details.load(folder);
        state.take_album(album);
        if state.is_provisional() {
            state.wait_for_details(patience);
        }

        let mut items = std::mem::take(&mut state.items);
        let resumed = state.find_item_index_by_paths(&saved_paths, &items);
        if let Some(index) = resumed.filter(|_| has_old_order) {
            state.queue_order = QueueOrder {
                resumed_at: Some(ResumedAt::new(&items[index], true)),
                seen: vec![items[index].id.clone()],
            };
        }
        state.queue_order.arrange(&mut items, state.sort_mode);
        if !state.is_provisional() {
            state.queue_order.forget_if_plain(&items, state.sort_mode);
        }

        if saved_paths.is_empty() {
            state.current_index = saved_index.min(items.len().saturating_sub(1));
        } else if items.is_empty() {
            state.position_without_items = saved_paths;
        } else if let Some(index) = state.find_item_index_by_paths(&saved_paths, &items) {
            state.current_index = index;
        } else {
            // Last saved file is gone (renamed outside the app, deleted, etc.)
            state.transient_session_reset = true;
        }

        state.items = items;
        state.drop_legacy_undo_entries();
        if state
            .current_item()
            .is_some_and(|item| state.is_item_processed(item))
        {
            let next = state
                .find_next_unprocessed_from(state.current_index)
                .or_else(|| state.find_next_unprocessed_from(0));
            state.current_index = next.unwrap_or(state.current_index);
        }
        state.session_complete = state.pending_items() == 0;
        state.start_provisional(resumed.is_some());

        if state.current_index > 0 && !state.transient_session_reset && !state.session_complete {
            state.transient_resume_from = Some(state.current_index + 1);
        }
        Ok(state)
    }

    /// Replaces what is open. The caller has saved it first.
    pub(crate) fn replace_with(&mut self, mut next: Self) {
        next.locks = self.locks.clone();
        next.app_settings = std::mem::take(&mut self.app_settings);
        next.open_requests = self.open_requests;
        next.opening = self.opening.take();
        *self = next;
    }

    /// Leaves no workspace open. The caller has saved it first.
    pub(crate) fn clear_workspace(&mut self) {
        self.replace_with(Self::closed(
            Arc::clone(&self.storage),
            AppSettings::default(),
            Arc::clone(&self.details),
        ));
    }

    /// Puts in the queue what a walk found, not sorted yet, and starts reading
    /// what is not known of it. A reading still going on is replaced.
    fn take_album(&mut self, album: Album) {
        if let Some(found) = self.reading.take().and_then(|reading| reading.finished()) {
            self.known.add(found);
        }
        self.items = album.items;
        self.own_files = album.own;
        self.cached_subfolders = album.subfolders;
        self.subfolders_dirty = false;
        let is_everything = self.known.apply_to(&mut self.items);
        self.reading = self
            .folder_path
            .as_ref()
            .filter(|_| !is_everything)
            .map(|folder| {
                self.details
                    .read(folder, self.items.clone(), self.known.clone())
            });
    }

    fn wait_for_details(&mut self, patience: Duration) {
        let Some(reading) = &self.reading else {
            return;
        };
        let (found, is_everything) = reading.wait(patience);
        if is_everything {
            self.reading = None;
        }
        self.known.add(found);
        self.known.apply_to(&mut self.items);
    }

    /// Whether the files may still change places.
    fn is_provisional(&self) -> bool {
        self.reading.is_some() && self.sort_mode == SortMode::ExifDate
    }

    fn start_provisional(&mut self, resumed: bool) {
        if self.is_provisional() {
            let current = self.items.get(self.current_index);
            self.queue_order.start_provisional(current, resumed);
        }
    }

    /// Sorts the queue again if its dates have arrived. The file on screen
    /// stays, and nothing that was not seen ends up behind it.
    pub fn settle_queue(&mut self) {
        let Some(found) = self.reading.as_ref().and_then(Reading::finished) else {
            return;
        };
        let was_provisional = self.is_provisional();
        self.reading = None;
        self.known.add(found);
        self.known.apply_to(&mut self.items);
        if !was_provisional {
            return;
        }

        let current = self.current_item().map(|item| item.id.clone());
        self.queue_order
            .learn_date(|path| self.known.captured_at(path));
        if let Some(current) = &current {
            self.queue_order.see(current);
        }
        self.queue_order.settle(&mut self.items, self.sort_mode);
        self.current_index = current
            .and_then(|id| self.items.iter().position(|item| item.id == id))
            .unwrap_or(0);
        // The end of the provisional queue was not the end of the review.
        if self.session_complete {
            let next = self.current_index + 1;
            if let Some(index) =
                (next..self.items.len()).find(|&index| !self.is_item_processed(&self.items[index]))
            {
                self.current_index = index;
                self.session_complete = false;
            }
        }
        self.save_soon();
    }

    /// Kept for 0.2.0, in case the user goes back to it. The folder is open by
    /// now, so not being able to remember it is only worth a notice.
    pub(crate) fn remember_last_folder(&mut self) {
        self.app_settings.last_folder_path = self
            .folder_path
            .as_ref()
            .map(|path| path.to_string_lossy().to_string());
        if let Err(error) = self.storage.save_settings(&self.app_settings) {
            eprintln!("[QMO] Could not remember the last folder: {error}");
        }
    }

    fn pending_items(&self) -> usize {
        self.items
            .iter()
            .filter(|item| !self.is_item_processed(item))
            .count()
    }

    // Takes `&mut self` on purpose: this is what gets on screen, so it is also
    // where that is noted. The name keeps the `to_` shape the callers expect.
    #[allow(clippy::wrong_self_convention)]
    pub fn to_frontend_state(&mut self) -> FrontendState {
        if self.is_provisional() {
            if let Some(item) = self.items.get(self.current_index) {
                self.queue_order.see(&item.id);
            }
        }

        let folder_path = self
            .folder_path
            .as_ref()
            .map(|p| p.to_string_lossy().to_string());
        if self.subfolders_dirty {
            self.refresh_subfolders_cache();
        }

        FrontendState {
            workspace_id: self.workspace_id.as_ref().map(|id| id.as_str().to_string()),
            folder_path,
            current_index: self.current_index,
            total: self.items.len(),
            item: self.current_item().cloned(),
            sort_mode: self.sort_mode,
            scan_recursive: self.scan_recursive,
            rename_mode: self.rename_mode,
            armed_folder: self.armed_folder.clone(),
            recent_folders: self.recent_folders.clone(),
            favorite_folders: self.app_settings.favorite_folders.clone(),
            existing_subfolders: self.cached_subfolders.clone(),
            stats: self.stats.clone(),
            session_complete: self.session_complete,
            session_reset: false,
            resume_from: None,
            subfolder_media_count: None,
        }
    }

    pub fn take_transient_open_notices(&mut self) -> (bool, Option<usize>, Option<usize>) {
        let reset = self.transient_session_reset;
        self.transient_session_reset = false;
        (
            reset,
            self.transient_resume_from.take(),
            self.transient_subfolder_media.take(),
        )
    }

    pub fn current_item(&self) -> Option<&MediaItem> {
        self.items.get(self.current_index)
    }

    pub fn skip(&mut self, delta: i32) -> Result<(), String> {
        if self.items.is_empty() {
            return Ok(());
        }
        let len = self.items.len() as i32;

        if delta > 0 {
            if self.current_index as i32 >= len - 1 {
                self.session_complete = true;
                self.save_soon();
                return Ok(());
            }

            let next = (self.current_index as i32 + 1) as usize;
            self.stats.skipped += 1;
            self.current_index = next;
        } else if delta < 0 {
            let next = (self.current_index as i32 + delta).max(0) as usize;
            if next != self.current_index {
                self.current_index = next;
            }
        }

        self.session_complete = false;
        self.save_soon();
        Ok(())
    }

    pub fn dismiss_session_complete(&mut self) -> Result<(), String> {
        self.session_complete = false;
        self.save_soon();
        Ok(())
    }

    pub fn restart_queue(&mut self) -> Result<(), String> {
        let folder = self.folder_path.clone().ok_or("No folder open")?;
        let album = scan_album(&folder, self.scope())?;
        self.take_album(album);
        self.queue_order = QueueOrder::default();
        sort_items(&mut self.items, self.sort_mode);
        self.current_index = 0;
        self.start_provisional(false);
        self.session_complete = false;
        self.stats = SessionStats::default();
        self.counter_map.clear();
        self.processed_paths.clear();
        self.save();
        Ok(())
    }

    pub fn rename_current(&mut self, name: &str) -> Result<ActionResult, String> {
        let folder = self.folder_path.clone().ok_or("No folder open")?;
        if let Err(key) = self.settle_first() {
            return Ok(self.fail(&key));
        }
        if self.armed_folder.is_some() {
            return self.move_current_to_folder(self.armed_folder.clone(), Some(name.to_string()));
        }

        let feedback = sanitize_with_feedback(name);
        if feedback.sanitized.is_empty() {
            return Ok(self.fail("writeName"));
        }

        let item = self
            .current_item()
            .cloned()
            .ok_or("No media item selected")?;

        if let Some(used) = self.locks.first_in_use(&item.paths) {
            return Ok(self.in_use(&used));
        }

        let old_index = self.current_index;
        let sources: Vec<PathBuf> = item.paths.iter().map(PathBuf::from).collect();
        let extensions = extensions_for_paths(&sources);
        let dest_names = resolve_group_names(
            &folder,
            &feedback.sanitized,
            &extensions,
            self.rename_mode,
            &mut self.counter_map,
        )
        .ok_or("Invalid name")?;

        let _claim = match self.claim_moves(&sources, &dest_names, &folder) {
            Ok(claim) => claim,
            Err(used) => return Ok(self.in_use(&used)),
        };
        let completed = execute_moves(&sources, &dest_names, &folder)?;
        self.mark_item_processed(&item);
        let new_paths: Vec<String> = completed
            .iter()
            .map(|(dest, _)| dest.to_string_lossy().to_string())
            .collect();
        self.mark_paths_processed(&new_paths);
        let undo_moves = completed
            .into_iter()
            .map(|(dest, source)| PathPair {
                from: dest.to_string_lossy().to_string(),
                to: source.to_string_lossy().to_string(),
            })
            .collect();

        let adjusted_to = feedback.was_modified.then(|| feedback.sanitized.clone());

        self.push_undo(UndoAction::Rename {
            moves: undo_moves,
            focus_paths: item.paths.clone(),
            stat_kind: UndoStatKind::Renamed,
        });
        self.stats.renamed += 1;
        self.refresh_after_rename(old_index, &new_paths)?;
        Ok(match adjusted_to {
            Some(name) => self.ok_with("action.renamedAdjusted", vec![("name", name)]),
            None => self.ok("action.renamed"),
        })
    }

    pub fn trash_current(&mut self) -> Result<ActionResult, String> {
        let folder = self.folder_path.clone().ok_or("No folder open")?;
        if let Err(key) = self.settle_first() {
            return Ok(self.fail(&key));
        }
        let item = self
            .current_item()
            .cloned()
            .ok_or("No media item selected")?;

        if let Some(used) = self.locks.first_in_use(&item.paths) {
            return Ok(self.in_use(&used));
        }

        let deleted_dir = folder.join("_deleted");
        std::fs::create_dir_all(&deleted_dir).map_err(|e| e.to_string())?;

        let sources: Vec<PathBuf> = item.paths.iter().map(PathBuf::from).collect();
        let dest_names = resolve_group_trash_names(&deleted_dir, &sources);
        let _claim = match self.claim_moves(&sources, &dest_names, &deleted_dir) {
            Ok(claim) => claim,
            Err(used) => return Ok(self.in_use(&used)),
        };
        let completed = execute_moves(&sources, &dest_names, &deleted_dir)?;
        self.mark_item_processed(&item);
        let undo_moves = completed
            .into_iter()
            .map(|(dest, source)| PathPair {
                from: dest.to_string_lossy().to_string(),
                to: source.to_string_lossy().to_string(),
            })
            .collect();

        self.push_undo(UndoAction::Trash {
            moves: undo_moves,
            focus_paths: item.paths.clone(),
            stat_kind: UndoStatKind::Trashed,
        });
        self.stats.trashed += 1;
        self.remove_current_from_queue()?;
        Ok(self.ok("action.trashed"))
    }

    pub fn move_current_to_folder(
        &mut self,
        folder_rel: Option<String>,
        name: Option<String>,
    ) -> Result<ActionResult, String> {
        let root = self.folder_path.clone().ok_or("No folder open")?;
        if let Err(key) = self.settle_first() {
            return Ok(self.fail(&key));
        }
        let rel = folder_rel
            .or_else(|| self.armed_folder.clone())
            .ok_or("Choose a folder first")?;
        let rel = validate_rel_folder(&root, &rel)?;
        let dest_dir = resolve_dest_dir(&root, &rel)?;

        let item = self
            .current_item()
            .cloned()
            .ok_or("No media item selected")?;
        if let Some(used) = self.locks.first_in_use(&item.paths) {
            return Ok(self.in_use(&used));
        }

        let sources: Vec<PathBuf> = item.paths.iter().map(PathBuf::from).collect();
        let extensions = extensions_for_paths(&sources);

        let dest_names = if let Some(ref raw_name) = name {
            let feedback = sanitize_with_feedback(raw_name);
            if feedback.sanitized.is_empty() {
                resolve_group_original_names(&dest_dir, &sources)
            } else {
                resolve_group_names(
                    &dest_dir,
                    &feedback.sanitized,
                    &extensions,
                    self.rename_mode,
                    &mut self.counter_map,
                )
                .ok_or("Invalid name")?
            }
        } else {
            resolve_group_original_names(&dest_dir, &sources)
        };

        let _claim = match self.claim_moves(&sources, &dest_names, &dest_dir) {
            Ok(claim) => claim,
            Err(used) => return Ok(self.in_use(&used)),
        };
        let completed = execute_moves(&sources, &dest_names, &dest_dir)?;
        self.mark_item_processed(&item);
        let undo_moves = completed
            .into_iter()
            .map(|(dest, source)| PathPair {
                from: dest.to_string_lossy().to_string(),
                to: source.to_string_lossy().to_string(),
            })
            .collect();

        self.remember_folder(&rel);
        self.mark_subfolders_dirty();
        self.push_undo(UndoAction::MoveToFolder {
            moves: undo_moves,
            focus_paths: item.paths.clone(),
            stat_kind: UndoStatKind::Moved,
        });
        self.stats.moved += 1;
        self.remove_current_from_queue()?;
        Ok(self.ok("action.savedToFolder"))
    }

    /// Registers a finished trim so it can be undone. The files are already in
    /// place: see [`crate::trim`]. The trimmed video has another name than the
    /// one in `focus_paths` when its container changed. `early_ms` is how long
    /// before the marker it starts.
    pub(crate) fn record_trim(
        &mut self,
        report: &CutReport,
        focus_paths: Vec<String>,
        early_ms: u64,
    ) -> Result<ActionResult, String> {
        /// Less than this passes for the marker itself.
        const NOTICEABLE_MS: u64 = 500;

        let output = &report.outputs[0];
        let backup = report.backup.as_ref().ok_or("The original was not kept.")?;
        let trimmed = output.to_string_lossy().to_string();
        if let Some(index) = self.items.iter().position(|item| item.paths == focus_paths) {
            // Only fails for an index outside the queue.
            let _ = self.update_item_after_rename(index, std::slice::from_ref(&trimmed));
        }
        self.push_trim(output, backup, Path::new(&focus_paths[0]));
        // Failing to save is only a notice for the user, but the note has to
        // stay until the session knows as much.
        if self.save() {
            if let Some(note) = &report.note {
                let _ = std::fs::remove_file(note);
            }
        }
        let mut result = if early_ms < NOTICEABLE_MS {
            self.ok("action.trimmed")
        } else {
            let seconds = format!("{:.1}", early_ms as f64 / 1000.0);
            self.ok_with("action.trimmedEarlier", vec![("seconds", seconds)])
        };
        result.notes = report
            .warnings
            .iter()
            .map(|warning| match warning {
                CutWarning::TracksDropped => "action.trimTracksDropped".to_string(),
                CutWarning::GapKept => "action.trimGapKept".to_string(),
            })
            .collect();
        Ok(result)
    }

    /// The undo entry of a video at `original` that is now in `backup`, with
    /// its trimmed version in `output`.
    pub(crate) fn push_trim(&mut self, output: &Path, backup: &Path, original: &Path) {
        let fingerprint = Fingerprint::of(output).ok();
        let original = original.to_string_lossy().to_string();
        let trimmed = output.to_string_lossy().to_string();
        let focus_paths = vec![original.clone()];
        let moves = vec![PathPair {
            from: backup.to_string_lossy().to_string(),
            to: original,
        }];
        self.push_undo(if trimmed == focus_paths[0] {
            UndoAction::TrimVideo {
                moves,
                focus_paths,
                stat_kind: UndoStatKind::None,
                trimmed: fingerprint,
            }
        } else {
            UndoAction::ConvertMedia {
                moves,
                focus_paths,
                stat_kind: UndoStatKind::None,
                remove_paths: vec![trimmed],
                fingerprints: vec![fingerprint],
            }
        });
    }

    /// [`undo_last_watched`](Self::undo_last_watched) when nobody is watching.
    #[cfg(test)]
    pub fn undo_last(&mut self) -> Result<ActionResult, String> {
        self.undo_last_watched(&|_| true)
    }

    /// `watch` only hears of a block, which can take a while.
    pub fn undo_last_watched(&mut self, watch: Watcher) -> Result<ActionResult, String> {
        if let Err(key) = self.settle_block() {
            return Ok(self.fail(&key));
        }
        if let Some(UndoAction::Block { .. }) = self.undo_stack.last() {
            return self.undo_block(watch);
        }
        let last = self.undo_stack.last_mut().ok_or("Nothing to undo")?;
        // Another computer may have opened this album meanwhile.
        for pair in last.moves_mut() {
            backups::follow(&mut pair.from);
        }
        let action = last.clone();

        let (moves, focus_paths, stat_kind) = match &action {
            UndoAction::Rename {
                moves,
                focus_paths,
                stat_kind,
            }
            | UndoAction::Trash {
                moves,
                focus_paths,
                stat_kind,
            }
            | UndoAction::MoveToFolder {
                moves,
                focus_paths,
                stat_kind,
            }
            | UndoAction::TrimVideo {
                moves,
                focus_paths,
                stat_kind,
                ..
            }
            | UndoAction::ConvertMedia {
                moves,
                focus_paths,
                stat_kind,
                ..
            } => (moves.clone(), focus_paths.clone(), *stat_kind),

            // Dropped when the session loads, so this is only reachable if the
            // file changed underneath us. The feature that wrote them is gone,
            // so there is nothing to put back. A block never gets here.
            UndoAction::LegacyFlattenToRoot { .. } | UndoAction::Block { .. } => {
                self.undo_stack.pop();
                return Ok(self.fail("action.undoUnavailable"));
            }
        };

        let mut touched: Vec<&String> = moves
            .iter()
            .flat_map(|pair| [&pair.from, &pair.to])
            .collect();
        if let UndoAction::ConvertMedia { remove_paths, .. } = &action {
            touched.extend(remove_paths);
        }
        let _claim = match self.locks.claim(&[], &touched) {
            Ok(claim) => claim,
            Err(used) => return Ok(self.in_use(&used)),
        };

        let written = written_by(&action);
        let remaining = pending(&moves, written.as_deref().unwrap_or_default());
        let resumed = remaining.len() < moves.len();
        if !remaining.is_empty() && self.are_gone(moves.iter().map(|pair| pair.from.as_str())) {
            // It would stand in the way of the older ones forever.
            self.undo_stack.pop();
            self.save();
            return Ok(self.fail("action.undoGone"));
        }
        let in_the_way = match &written {
            Some(results) => InTheWay::MakesWay(results),
            None => InTheWay::Blocks,
        };
        let kept = match restore(&remaining, in_the_way) {
            Ok(kept) => kept,
            Err(RestoreError::Taken(path)) => {
                let args = vec![("name", file_name(&path))];
                return Ok(self.result(false, "action.undoBlocked", args));
            }
            Err(RestoreError::Missing(path)) => {
                let args = vec![("name", file_name(&path))];
                return Ok(self.result(false, "action.undoMissing", args));
            }
            Err(RestoreError::Failed(error)) => return Err(error),
        };

        self.undo_stack.pop();
        for pair in &moves {
            backups::tidy_after(Path::new(&pair.from));
        }
        self.revert_stat(stat_kind);
        self.unmark_paths(&focus_paths);
        for pair in &moves {
            self.unmark_path(&pair.from);
            self.unmark_path(&pair.to);
        }
        self.session_complete = false;
        self.apply_undo_to_queue(&action, &focus_paths, &moves);
        if resumed || !kept.is_empty() {
            self.rescan_preserving_position(&focus_paths);
        }
        self.save();
        Ok(match kept.as_slice() {
            [] => self.ok("action.undone"),
            [place] => self.ok_with("action.undoneKept", vec![("name", file_name(place))]),
            [first, ..] => self.ok_with(
                "action.undoneKeptMany",
                vec![
                    ("count", kept.len().to_string()),
                    ("name", file_name(first)),
                ],
            ),
        })
    }

    fn find_item_index_by_paths(&self, paths: &[String], items: &[MediaItem]) -> Option<usize> {
        if paths.is_empty() {
            return None;
        }
        items
            .iter()
            .position(|item| item.paths == paths)
            .or_else(|| {
                items.iter().position(|item| {
                    paths
                        .iter()
                        .any(|focus| item.paths.iter().any(|path| path == focus))
                })
            })
    }

    fn mark_item_processed(&mut self, item: &MediaItem) {
        self.processed_paths.insert(item.id.clone());
        self.mark_paths_processed(&item.paths);
    }

    fn mark_paths_processed(&mut self, paths: &[String]) {
        for path in paths {
            self.processed_paths.insert(path.clone());
        }
    }

    fn unmark_path(&mut self, path: &str) {
        self.processed_paths.remove(path);
    }

    fn unmark_paths(&mut self, paths: &[String]) {
        for path in paths {
            self.unmark_path(path);
        }
    }

    fn is_item_processed(&self, item: &MediaItem) -> bool {
        self.processed_paths.contains(&item.id)
            || item
                .paths
                .iter()
                .any(|path| self.processed_paths.contains(path))
    }

    fn find_next_unprocessed_from(&self, start: usize) -> Option<usize> {
        if self.items.is_empty() {
            return None;
        }

        let start = start.min(self.items.len().saturating_sub(1));
        (start..self.items.len()).find(|&index| !self.is_item_processed(&self.items[index]))
    }

    fn advance_after_processing(&mut self, from_index: usize, step_forward: bool) {
        if self.items.is_empty() {
            self.current_index = 0;
            self.session_complete = true;
            return;
        }

        let start = if step_forward {
            (from_index + 1).min(self.items.len().saturating_sub(1))
        } else {
            from_index.min(self.items.len().saturating_sub(1))
        };

        if let Some(next) = self.find_next_unprocessed_from(start) {
            self.current_index = next;
            self.session_complete = false;
            return;
        }

        if let Some(next) = self.find_next_unprocessed_from(0) {
            self.current_index = next;
            self.session_complete = false;
        } else {
            self.session_complete = true;
        }
    }

    /// The whole queue, to be looked at in any order.
    pub fn list_items(&self) -> QueueItems {
        let processed = self
            .items
            .iter()
            .filter(|item| self.is_item_processed(item));
        QueueItems {
            items: self.items.clone(),
            processed: processed.map(|item| item.id.clone()).collect(),
        }
    }

    /// Puts the file at `path` on screen. By path and never by position, which
    /// the window may know from an older queue. `false` if it is not there any
    /// more, and then nothing changes.
    pub fn go_to(&mut self, path: &str) -> bool {
        let holds = |item: &MediaItem| item.paths.iter().any(|own| own == path);
        let Some(index) = self.items.iter().position(holds) else {
            return false;
        };
        self.current_index = index;
        self.session_complete = false;
        self.save_soon();
        true
    }

    /// Takes in what a finished job did, in the workspace it was started in,
    /// open or not: replaced originals can be undone from there. New files also
    /// join the open queue, without moving it from where it is.
    ///
    /// `false` if there is no workspace to keep the undo: the user has to be
    /// told, because only the backups are left. After an error nothing may be
    /// taken for finished; doing it again is safe, even once it was undone.
    pub fn record_batch(&mut self, job: &BatchJobStatus) -> Result<bool, String> {
        let mut job = job.clone();
        if job.replacements.is_empty() && !job.replaces_originals {
            self.take_in(&job, &[]);
            self.storage.flush()?;
            return Ok(true);
        }
        let mut registered = self.storage.workspaces()?.into_iter();
        let owner = registered.find(|entry| Some(&entry.id) == job.workspace_id.as_ref());
        let Some(owner) = owner else {
            self.take_in(&job, &renames(&job));
            return Ok(job.replacements.is_empty());
        };

        let is_open = self.workspace_id.as_ref() == Some(&owner.id);
        let root = match &self.folder_path {
            Some(folder) if is_open => folder.clone(),
            _ => PathBuf::from(&owner.path),
        };
        if let Some(old_root) = job.workspace_root.take() {
            for path in paths_of(&mut job) {
                *path = rebase(&old_root, &root, path);
            }
        }
        for replaced in &mut job.replacements {
            backups::follow(&mut replaced.backup_path);
        }
        let renamed = renames(&job);
        let replacements = &job.replacements;
        let backups = replacements.iter().map(|item| item.backup_path.as_str());
        // Already undone, or the user deleted them.
        let is_over =
            !replacements.is_empty() && is_present(&owner) && are_all_gone(&root, backups);
        if !is_over && is_open {
            if !replacements.is_empty() && !has_conversion(&self.undo_stack, replacements) {
                self.push_undo(conversion(replacements));
            }
        } else if !is_over && !(replacements.is_empty() && renamed.is_empty()) {
            self.storage.change_session(&owner.id, |session| {
                if !replacements.is_empty() && !has_conversion(&session.undo_stack, replacements) {
                    push_capped(&mut session.undo_stack, conversion(replacements));
                }
                follow_renames(session, &renamed);
            })?;
        }
        // The open queue can show some of those files too.
        self.take_in(&job, &renamed);
        // Saving is retried on its own, but here it has to have worked.
        self.storage.flush()?;
        Ok(true)
    }

    /// Shows in the open queue the files that `job` wrote. `renamed` are the
    /// ones it left under another name.
    fn take_in(&mut self, job: &BatchJobStatus, renamed: &[(String, String)]) {
        let is_here = |path: &str| {
            let album = self.folder_path.as_deref();
            album.is_some_and(|album| is_inside(album, path))
        };
        let replaced = job.replacements.iter().map(|done| &done.converted_path);
        if !outputs(job).chain(replaced).any(|path| is_here(path)) {
            return;
        }

        for (from, to) in renamed {
            if self.processed_paths.contains(from) {
                self.processed_paths.insert(to.clone());
            }
        }
        let current = self.current_item().map(|item| item.paths.clone());
        let mut focus = current.unwrap_or_default();
        for (from, to) in renamed {
            if focus.contains(from) {
                focus.push(to.clone());
            }
        }
        let was_complete = self.session_complete;
        let known: HashSet<String> = self
            .items
            .iter()
            .flat_map(|item| item.paths.iter())
            .chain(renamed.iter().map(|(_, to)| to))
            .cloned()
            .collect();
        self.rescan_preserving_position(&focus);
        if was_complete {
            // Unless the job brought something to review.
            self.session_complete = self.items.iter().all(|item| {
                self.is_item_processed(item) || item.paths.iter().any(|path| known.contains(path))
            });
        }
        self.save();
    }

    /// Whether none of `files` of the open album exists any more.
    fn are_gone<'a>(&self, files: impl IntoIterator<Item = &'a str>) -> bool {
        let workspace = self
            .workspace_id
            .as_ref()
            .and_then(|id| self.storage.workspace(id).ok());
        match (&self.folder_path, workspace) {
            (Some(album), Some(workspace)) => is_present(&workspace) && are_all_gone(album, files),
            _ => false,
        }
    }

    pub(crate) fn rescan_where_it_is(&mut self) {
        let current_paths = self
            .current_item()
            .map(|item| item.paths.clone())
            .unwrap_or_default();
        self.rescan_preserving_position(&current_paths);
    }

    /// Re-scans the open folder and keeps the queue on `focus_paths` when it
    /// still exists, otherwise on the closest position.
    fn rescan_preserving_position(&mut self, focus_paths: &[String]) {
        let Some(folder) = self.folder_path.clone() else {
            return;
        };
        let previous_index = self.current_index;
        let Ok(album) = scan_album(&folder, self.scope()) else {
            return;
        };
        self.take_album(album);
        self.queue_order.arrange(&mut self.items, self.sort_mode);

        if let Some(idx) = self.find_item_index_by_paths(focus_paths, &self.items) {
            self.current_index = idx;
        } else if self.items.is_empty() {
            self.current_index = 0;
        } else {
            self.current_index = previous_index.min(self.items.len() - 1);
        }
        self.session_complete = self.items.is_empty();
        self.start_provisional(true);
    }

    fn scope(&self) -> Scope {
        if self.scan_recursive {
            Scope::WithSubfolders
        } else {
            Scope::Root
        }
    }

    pub fn batch_presets(&self) -> Vec<crate::batch::BatchPreset> {
        self.app_settings.batch_presets.clone()
    }

    pub fn save_batch_preset(
        &mut self,
        preset: crate::batch::BatchPreset,
    ) -> Result<Vec<crate::batch::BatchPreset>, String> {
        if let Some(existing) = self
            .app_settings
            .batch_presets
            .iter_mut()
            .find(|p| p.id == preset.id)
        {
            *existing = preset;
        } else {
            self.app_settings.batch_presets.push(preset);
        }
        self.storage.save_settings(&self.app_settings)?;
        Ok(self.app_settings.batch_presets.clone())
    }

    pub fn delete_batch_preset(
        &mut self,
        id: &str,
    ) -> Result<Vec<crate::batch::BatchPreset>, String> {
        self.app_settings.batch_presets.retain(|p| p.id != id);
        self.storage.save_settings(&self.app_settings)?;
        Ok(self.app_settings.batch_presets.clone())
    }

    /// Remembers the last used batch settings. Destructive output modes are
    /// never remembered as such: they come back as "write to a subfolder" so
    /// the confirmation dialog has to be answered again.
    pub fn remember_batch_settings(
        &mut self,
        settings: &crate::batch::BatchSettings,
    ) -> Result<(), String> {
        let mut stored = settings.clone();
        if matches!(
            stored.output,
            crate::batch::OutputMode::ReplaceOriginal { .. }
        ) {
            stored.output = crate::batch::OutputMode::default();
        }
        self.app_settings.last_batch_settings = Some(stored);
        self.storage.save_settings(&self.app_settings)
    }

    pub fn set_armed_folder(&mut self, folder: Option<String>) -> Result<(), String> {
        if let Some(ref rel) = folder {
            let root = self.folder_path.clone().ok_or("No folder open")?;
            let validated = validate_rel_folder(&root, rel)?;
            self.armed_folder = Some(validated);
        } else {
            self.armed_folder = None;
        }
        self.save_soon();
        Ok(())
    }

    pub fn toggle_favorite(&mut self, folder: &str) -> Result<(), String> {
        let folder = folder.trim().replace('\\', "/");
        if let Some(pos) = self
            .app_settings
            .favorite_folders
            .iter()
            .position(|f| f == &folder)
        {
            self.app_settings.favorite_folders.remove(pos);
        } else {
            self.app_settings.favorite_folders.push(folder);
        }
        self.storage.save_settings(&self.app_settings)?;
        Ok(())
    }

    pub fn set_options(
        &mut self,
        sort_mode: SortMode,
        scan_recursive: bool,
        rename_mode: RenameMode,
    ) -> Result<(), String> {
        let current_paths = self
            .current_item()
            .map(|item| item.paths.clone())
            .unwrap_or_default();
        let recursive_changed = self.scan_recursive != scan_recursive;
        let sort_changed = self.sort_mode != sort_mode;

        // First, because it can fail and nothing may have changed then.
        let rescanned = match &self.folder_path {
            Some(folder) if recursive_changed => {
                let scope = if scan_recursive {
                    Scope::WithSubfolders
                } else {
                    Scope::Root
                };
                Some(scan_album(folder, scope)?)
            }
            _ => None,
        };
        self.sort_mode = sort_mode;
        self.scan_recursive = scan_recursive;
        self.rename_mode = rename_mode;

        if self.folder_path.is_some() {
            if sort_changed {
                self.queue_order = QueueOrder::default();
            }
            if let Some(album) = rescanned {
                self.take_album(album);
            }
            if sort_changed || recursive_changed {
                self.queue_order.arrange(&mut self.items, self.sort_mode);
            }

            if !current_paths.is_empty() {
                self.current_index = self
                    .find_item_index_by_paths(&current_paths, &self.items)
                    .unwrap_or_else(|| self.current_index.min(self.items.len().saturating_sub(1)));
            } else {
                self.current_index = self.current_index.min(self.items.len().saturating_sub(1));
            }
            if sort_changed || recursive_changed {
                self.start_provisional(true);
            }
        }
        self.save();
        Ok(())
    }

    pub fn set_locale(&mut self, locale: String) -> Result<(), String> {
        self.app_settings.locale = locale;
        self.storage.save_settings(&self.app_settings)?;
        Ok(())
    }

    pub fn set_ui_preferences(
        &mut self,
        layout_mode: LayoutMode,
        show_metadata: bool,
        video_with_sound: bool,
        show_shortcuts: bool,
    ) -> Result<AppSettings, String> {
        self.app_settings.layout_mode = layout_mode;
        self.app_settings.show_metadata = show_metadata;
        self.app_settings.video_with_sound = video_with_sound;
        self.app_settings.show_shortcuts = show_shortcuts;
        self.storage.save_settings(&self.app_settings)?;
        Ok(self.app_settings.clone())
    }

    pub fn set_preview_cache_limit(&mut self, gigabytes: u32) -> Result<(), String> {
        self.app_settings.preview_cache_gb = gigabytes;
        self.storage.save_settings(&self.app_settings)
    }

    pub fn complete_first_run(&mut self) -> Result<(), String> {
        self.app_settings.first_run_completed = true;
        self.storage.save_settings(&self.app_settings)
    }

    fn remember_folder(&mut self, folder: &str) {
        self.recent_folders.retain(|f| f != folder);
        self.recent_folders.insert(0, folder.to_string());
        self.recent_folders.truncate(12);
    }

    fn remove_current_from_queue(&mut self) -> Result<(), String> {
        let index = self.current_index;
        if index < self.items.len() {
            self.items.remove(index);
        }

        if self.items.is_empty() {
            self.current_index = 0;
            self.session_complete = true;
        } else {
            self.advance_after_processing(index, false);
        }

        self.save();
        Ok(())
    }

    fn refresh_after_rename(
        &mut self,
        old_index: usize,
        new_paths: &[String],
    ) -> Result<(), String> {
        if self.items.is_empty() {
            self.current_index = 0;
            self.session_complete = true;
            self.save();
            return Ok(());
        }

        let updated_id = self.update_item_after_rename(old_index, new_paths)?;
        let advance_from = if self.sort_mode == SortMode::FileName {
            sort_items(&mut self.items, self.sort_mode);
            self.items
                .iter()
                .position(|item| item.id == updated_id)
                .unwrap_or(old_index)
        } else {
            old_index
        };

        self.advance_after_processing(advance_from, true);
        self.save();
        Ok(())
    }

    fn update_item_after_rename(
        &mut self,
        index: usize,
        new_paths: &[String],
    ) -> Result<String, String> {
        let missing = "Renamed item missing from queue";
        let old = self.items.get(index).ok_or(missing)?.id.clone();
        self.follow_rename(&old, &new_paths[0]);
        let item = self.items.get_mut(index).ok_or(missing)?;
        item.set_paths(new_paths.to_vec());
        refresh_item_size(item);
        Ok(item.id.clone())
    }

    /// Everything known about a file by its name, except the queue itself.
    fn follow_rename(&mut self, old: &str, new: &str) {
        self.known.rename(old, new);
        self.queue_order.rename(old, new);
        if let Some(reading) = &mut self.reading {
            reading.rename(old, new);
        }
    }

    fn insert_item_sorted(&mut self, mut item: MediaItem) {
        self.known.apply_to(std::slice::from_mut(&mut item));
        if self.is_provisional() {
            // It is about to be on screen, and finds its place with the rest.
            let index = self.current_index.min(self.items.len());
            self.items.insert(index, item);
        } else {
            self.items.push(item);
            self.queue_order.arrange(&mut self.items, self.sort_mode);
        }
    }

    fn apply_undo_to_queue(
        &mut self,
        action: &UndoAction,
        focus_paths: &[String],
        moves: &[PathPair],
    ) {
        match action {
            UndoAction::Rename { .. } => {
                let post_rename_paths: Vec<String> =
                    moves.iter().map(|pair| pair.from.clone()).collect();
                if let Some(idx) = self.find_item_index_by_paths(&post_rename_paths, &self.items) {
                    let _ = self.update_item_after_rename(idx, focus_paths);
                    self.current_index = if self.sort_mode == SortMode::FileName {
                        sort_items(&mut self.items, self.sort_mode);
                        self.find_item_index_by_paths(focus_paths, &self.items)
                            .unwrap_or(idx)
                    } else {
                        idx
                    };
                } else if let Some(idx) = self.find_item_index_by_paths(focus_paths, &self.items) {
                    self.current_index = idx;
                }
            }
            UndoAction::Trash { .. } | UndoAction::MoveToFolder { .. } => {
                let item = build_media_item_from_paths(focus_paths);
                self.insert_item_sorted(item);
                if let Some(idx) = self.find_item_index_by_paths(focus_paths, &self.items) {
                    self.current_index = idx;
                }
                if matches!(action, UndoAction::MoveToFolder { .. }) {
                    self.mark_subfolders_dirty();
                }
            }
            UndoAction::LegacyFlattenToRoot { .. } | UndoAction::Block { .. } => {}
            UndoAction::ConvertMedia { .. } => {
                self.rescan_preserving_position(focus_paths);
            }
            UndoAction::TrimVideo { .. } => {
                if let Some(idx) = self.find_item_index_by_paths(focus_paths, &self.items) {
                    self.current_index = idx;
                    if let Some(item) = self.items.get_mut(idx) {
                        refresh_item_size(item);
                    }
                }
            }
        }

        if self.items.is_empty() {
            self.current_index = 0;
        } else {
            self.current_index = self.current_index.min(self.items.len().saturating_sub(1));
        }
    }

    fn refresh_subfolders_cache(&mut self) {
        self.cached_subfolders = self
            .folder_path
            .as_ref()
            .and_then(|path| read_album(path, Scope::Root).ok())
            .map(|album| album.subfolders)
            .unwrap_or_default();
        self.subfolders_dirty = false;
    }

    fn mark_subfolders_dirty(&mut self) {
        self.subfolders_dirty = true;
    }

    fn push_undo(&mut self, action: UndoAction) {
        if push_capped(&mut self.undo_stack, action) {
            self.undo_overflow_notified = true;
        }
    }

    /// Sessions written before 0.1.5 can carry "gather to root" undo entries.
    /// The feature is gone, so they cannot be replayed: drop them and take
    /// their moves back out of the counter they inflated.
    fn drop_legacy_undo_entries(&mut self) {
        let flattened: u32 = self
            .undo_stack
            .iter()
            .filter_map(|action| match action {
                UndoAction::LegacyFlattenToRoot { moves, .. } => Some(moves.len() as u32),
                _ => None,
            })
            .sum();

        if flattened == 0 {
            return;
        }

        self.undo_stack
            .retain(|action| !matches!(action, UndoAction::LegacyFlattenToRoot { .. }));
        self.stats.moved = self.stats.moved.saturating_sub(flattened);
    }

    fn revert_stat(&mut self, kind: UndoStatKind) {
        match kind {
            UndoStatKind::Renamed => {
                self.stats.renamed = self.stats.renamed.saturating_sub(1);
            }
            UndoStatKind::Trashed => {
                self.stats.trashed = self.stats.trashed.saturating_sub(1);
            }
            UndoStatKind::Moved => {
                self.stats.moved = self.stats.moved.saturating_sub(1);
            }
            UndoStatKind::None => {}
        }
    }

    /// What is open, as it has to be saved. `None` with nothing open.
    pub(crate) fn snapshot(&self) -> Option<Snapshot> {
        let id = self.workspace_id.clone()?;
        let folder = self.folder_path.as_ref()?;
        let mut processed_paths: Vec<String> = self.processed_paths.iter().cloned().collect();
        processed_paths.sort_unstable();
        let mut queue_order = self.queue_order.clone();
        if let Some(item) = self.current_item().filter(|_| self.is_provisional()) {
            queue_order.see(&item.id);
        }
        let session = SessionData {
            schema_version: SCHEMA_VERSION,
            saved_at: None,
            folder_path: folder.to_string_lossy().to_string(),
            identity: self.folder_identity.clone(),
            current_index: self.current_index,
            current_item_paths: self.current_item().map_or_else(
                || self.position_without_items.clone(),
                |item| item.paths.clone(),
            ),
            sort_mode: self.sort_mode,
            scan_recursive: self.scan_recursive,
            rename_mode: self.rename_mode,
            counter_map: self.counter_map.clone(),
            recent_folders: self.recent_folders.clone(),
            armed_folder: self.armed_folder.clone(),
            undo_stack: self.undo_stack.clone(),
            stats: self.stats.clone(),
            processed_paths,
            queue_order: Some(queue_order),
            last_block: self.last_block.clone(),
        };
        let summary = WorkspaceSummary {
            total: self.items.len(),
            pending: self.pending_items(),
            stats: self.stats.clone(),
        };
        Some(Snapshot {
            id,
            session,
            summary,
        })
    }

    /// For anything that moved files or changed the history.
    /// `false` if it could not be written yet, which the user already knows.
    pub(crate) fn save(&self) -> bool {
        self.snapshot()
            .is_none_or(|snapshot| self.storage.save_now(snapshot))
    }

    /// For moving through the queue, where only the position can be lost.
    fn save_soon(&self) {
        if let Some(snapshot) = self.snapshot() {
            self.storage.save_soon(snapshot);
        }
    }

    fn claim_moves(
        &self,
        sources: &[PathBuf],
        names: &[String],
        folder: &Path,
    ) -> Result<crate::file_locks::FileClaim, FileInUse> {
        let mut files = sources.to_vec();
        files.extend(names.iter().map(|name| folder.join(name)));
        self.locks.claim(&[], &files)
    }

    /// Nothing was changed: a job is using that file.
    pub(crate) fn in_use(&mut self, file: &FileInUse) -> ActionResult {
        self.result(false, "action.fileInUse", vec![("name", file.file_name())])
    }

    fn ok(&mut self, key: &str) -> ActionResult {
        self.result(true, key, Vec::new())
    }

    fn ok_with(&mut self, key: &str, args: Vec<(&str, String)>) -> ActionResult {
        self.result(true, key, args)
    }

    pub(crate) fn fail(&mut self, key: &str) -> ActionResult {
        self.result(false, key, Vec::new())
    }

    /// `key` indexes the UI's message table; the backend does not know the
    /// user's language and must not compose the sentence itself.
    fn result(&mut self, success: bool, key: &str, args: Vec<(&str, String)>) -> ActionResult {
        let undo_history_trimmed = self.undo_overflow_notified;
        self.undo_overflow_notified = false;

        ActionResult {
            success,
            message_key: key.to_string(),
            message_args: args
                .into_iter()
                .map(|(name, value)| (name.to_string(), value))
                .collect(),
            undo_history_trimmed,
            notes: Vec::new(),
            state: self.to_frontend_state(),
        }
    }
}

/// The files that `job` wrote.
fn outputs(job: &BatchJobStatus) -> impl Iterator<Item = &String> {
    let is_done = |item: &&BatchItemStatus| item.state == BatchItemState::Done;
    let done = job.items.iter().filter(is_done);
    done.filter_map(|item| item.output_path.as_ref())
}

/// The files that `job` left under another name, such as a photo that changed
/// format, and that name.
fn renames(job: &BatchJobStatus) -> Vec<(String, String)> {
    if !job.replaces_originals {
        return Vec::new();
    }
    let done = |item: &&BatchItemStatus| item.state == BatchItemState::Done;
    job.items
        .iter()
        .filter(done)
        .filter_map(|item| Some((item.source_path.clone(), item.output_path.clone()?)))
        .filter(|(from, to)| from != to)
        .collect()
}

fn paths_of(job: &mut BatchJobStatus) -> impl Iterator<Item = &mut String> {
    let replaced = job.replacements.iter_mut().flat_map(|done| {
        [
            &mut done.backup_path,
            &mut done.original_path,
            &mut done.converted_path,
        ]
    });
    let items = job
        .items
        .iter_mut()
        .flat_map(|item| std::iter::once(&mut item.source_path).chain(&mut item.output_path));
    replaced.chain(items)
}

/// Keeps the place and the progress of a session whose files got other names.
fn follow_renames(session: &mut SessionData, renamed: &[(String, String)]) {
    for (from, to) in renamed {
        if session.processed_paths.contains(from) && !session.processed_paths.contains(to) {
            session.processed_paths.push(to.clone());
        }
        if session.current_item_paths.contains(from) && !session.current_item_paths.contains(to) {
            session.current_item_paths.push(to.clone());
        }
    }
}

/// Whether the album itself is there, and not another disk with its path.
fn is_present(workspace: &Workspace) -> bool {
    Folder::probe(Path::new(&workspace.path))
        .is_ok_and(|folder| workspace.is_at(&folder) == Match::Same)
}

/// Returns whether the oldest actions had to go.
fn push_capped(stack: &mut Vec<UndoAction>, action: UndoAction) -> bool {
    stack.push(action);
    let overflow = stack.len().saturating_sub(MAX_UNDO);
    stack.drain(0..overflow);
    overflow > 0
}

/// The files that `action` left in the place of the originals. `None` for the
/// actions that only move files.
fn written_by(action: &UndoAction) -> Option<Vec<Written>> {
    match action {
        // The trimmed video has the name of the original.
        UndoAction::TrimVideo { moves, trimmed, .. } => Some(
            moves
                .iter()
                .map(|pair| Written {
                    path: PathBuf::from(&pair.to),
                    fingerprint: *trimmed,
                })
                .collect(),
        ),
        UndoAction::ConvertMedia {
            remove_paths,
            fingerprints,
            ..
        } => Some(
            remove_paths
                .iter()
                .enumerate()
                .map(|(index, path)| Written {
                    path: PathBuf::from(path),
                    fingerprint: fingerprints.get(index).copied().flatten(),
                })
                .collect(),
        ),
        _ => None,
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// The undo entry for files a batch replaced.
fn conversion(replacements: &[BatchReplacement]) -> UndoAction {
    let mut remove_paths: Vec<String> = Vec::new();
    let mut fingerprints = Vec::new();
    for replaced in replacements {
        if !remove_paths.contains(&replaced.converted_path) {
            remove_paths.push(replaced.converted_path.clone());
            fingerprints.push(replaced.converted_file);
        }
    }
    UndoAction::ConvertMedia {
        moves: replacements
            .iter()
            .map(|replaced| PathPair {
                from: replaced.backup_path.clone(),
                to: replaced.original_path.clone(),
            })
            .collect(),
        focus_paths: replacements
            .iter()
            .map(|replaced| replaced.original_path.clone())
            .collect(),
        stat_kind: UndoStatKind::None,
        remove_paths,
        fingerprints,
    }
}

/// Backups have unique names, so they are enough to recognise a batch. The
/// history may still know them by the folder of an older version.
fn has_conversion(stack: &[UndoAction], replacements: &[BatchReplacement]) -> bool {
    let is_same = |one: &str, other: &str| {
        let place = |path: &str| backups::current_path(Path::new(path));
        same_path(
            &place(one).to_string_lossy(),
            &place(other).to_string_lossy(),
        )
    };
    stack.iter().any(|action| {
        matches!(action, UndoAction::ConvertMedia { moves, .. }
        if moves.len() == replacements.len()
            && moves
                .iter()
                .zip(replacements)
                .all(|(pair, replaced)| is_same(&pair.from, &replaced.backup_path)))
    })
}

/// An album whose disk went away looks empty, and must not be taken for one.
fn scan_album(folder: &Path, scope: Scope) -> Result<Album, String> {
    read_album(folder, scope)
        .and_then(|album| {
            std::fs::read_dir(folder)
                .map(|_| album)
                .map_err(|error| error.to_string())
        })
        .map_err(|error| {
            eprintln!("[QMO] {} could not be read: {error}", folder.display());
            UNAVAILABLE.to_string()
        })
}

pub type SharedState = Mutex<AppState>;
