//! Opening, closing and managing the folders the user works on.
//!
//! Reading an album can take as long as its disk wants: a sleeping drive, a
//! network share that is gone. So the state is only locked to decide what to
//! open and, once everything is ready, to put it in place. Until that last
//! step nothing of the open workspace changes, in memory or on disk.

use crate::backups::recovery;
use crate::details::AlbumDetails;
use crate::file_locks::FileLocks;
use crate::media::{build_media_item_from_paths, is_media_extension, is_video_extension};
use crate::models::{MediaItem, SessionStats};
use crate::state::block::settle_before_opening;
use crate::state::AppState;
use crate::storage::folder::Match;
use crate::storage::{
    same_path, Folder, ImportedFiles, SavedSession, Storage, Workspace, WorkspaceId,
    WorkspaceSummary, ALREADY_REGISTERED, DIFFERENT_ALBUM, OTHER_SESSION, UNAVAILABLE,
    UNUSED_SESSION,
};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How often to start over when the workspace being opened changes meanwhile.
const ATTEMPTS: usize = 3;
/// How long the list of workspaces waits to know which folders are there.
const AVAILABILITY_WAIT: Duration = Duration::from_millis(1500);
/// How long an album waits for the dates of files never opened before. Most are
/// ready by then and the queue does not have to change its order later.
const DETAILS_WAIT: Duration = Duration::from_millis(400);

#[derive(Debug, Clone)]
pub enum Request {
    /// A folder, registered or not.
    Path(PathBuf),
    Known(WorkspaceId),
}

struct Target {
    id: WorkspaceId,
    folder: Folder,
    purpose: Purpose,
}

#[derive(Clone, Copy)]
enum Purpose {
    /// The folder was not on the list.
    Register,
    Open,
    /// The folder is a new place for a workspace that is already known.
    Relocate,
}

struct Prepared {
    target: Target,
    saved: SavedSession,
    state: AppState,
}

enum Outcome {
    Opened(ImportedFiles),
    /// The workspace changed while it was being read.
    Stale,
}

/// Opens a workspace. If the user asks for another one meanwhile, that one
/// wins and this returns without changing anything.
pub fn open(state: &Mutex<AppState>, request: &Request) -> Result<(), String> {
    let ticket = {
        let mut guard = lock(state)?;
        guard.open_requests += 1;
        guard.opening = Some(request.clone());
        guard.open_requests
    };
    let (storage, details, locks) = {
        let guard = lock(state)?;
        let (storage, details) = (Arc::clone(&guard.storage), Arc::clone(&guard.details));
        (storage, details, guard.locks.clone())
    };
    let folder = find_folder(&storage, request)?;

    for _ in 0..ATTEMPTS {
        let target = {
            let mut guard = lock(state)?;
            if guard.open_requests != ticket {
                return Ok(());
            }
            // What is open may be the same workspace: read its latest state.
            guard.storage.flush()?;
            let target = choose(&storage, request, folder.clone())?;
            guard.opening = Some(Request::Known(target.id.clone()));
            target
        };
        let prepared = prepare(&storage, &details, &locks, target, DETAILS_WAIT)?;
        let mut guard = lock(state)?;
        if guard.open_requests != ticket {
            return Ok(());
        }
        match put_in_place(&mut guard, prepared)? {
            Outcome::Opened(imported) => {
                let id = guard.workspace_id.clone();
                drop(guard);
                imported.delete();
                let mut guard = lock(state)?;
                // Another one may be open by now.
                if guard.workspace_id == id {
                    recovery::recover(&mut guard);
                }
                return Ok(());
            }
            Outcome::Stale => {}
        }
    }

    let mut guard = lock(state)?;
    if guard.open_requests != ticket {
        return Ok(());
    }
    open_exclusively(
        &mut guard,
        choose(&storage, request, folder)?,
        Duration::ZERO,
    )
}

impl AppState {
    /// [`open`] for callers that already have the state to themselves.
    #[cfg(test)]
    pub fn open_folder(&mut self, folder: PathBuf) -> Result<(), String> {
        self.open_now(&Request::Path(folder))
    }

    #[cfg(test)]
    pub fn open_now(&mut self, request: &Request) -> Result<(), String> {
        self.open_requests += 1;
        let storage = Arc::clone(&self.storage);
        let folder = find_folder(&storage, request)?;
        self.storage.flush()?;
        // Tests that do not care want the final order at once.
        let target = choose(&storage, request, folder)?;
        open_exclusively(self, target, Duration::from_secs(30))
    }

    /// Saves and closes. If it cannot be saved it stays open, with the error.
    pub fn close_workspace(&mut self) -> Result<(), String> {
        self.open_requests += 1;
        self.storage.flush()?;
        self.clear_workspace();
        Ok(())
    }

    /// Takes the workspace off the list, with its session. Nothing inside the
    /// album is touched, `_deleted` and the backups included.
    ///
    /// The archive of a history that was never used goes too, and it may be
    /// the only copy: without `confirmed`, that is an [`UNUSED_SESSION`] error.
    pub fn remove_workspace(&mut self, id: &WorkspaceId, confirmed: bool) -> Result<(), String> {
        let workspace = self.storage.workspace(id)?;
        if !confirmed && self.storage.has_unused_session(id) {
            return Err(UNUSED_SESSION.into());
        }
        let is_open = self.workspace_id.as_ref() == Some(id);
        // Its note goes with the session. If the album is not there, what was
        // left halfway is still in it, under one name or the other.
        if is_open {
            let _ = self.settle_first();
        } else if self.storage.block_file(id).exists() {
            let folder = Folder::probe(Path::new(&workspace.path));
            let _ = folder
                .and_then(|folder| settle_before_opening(&self.storage, &self.locks, id, &folder));
        }
        if is_open {
            // Keeps the timer from writing the session again.
            self.storage.discard_pending();
        }
        let removed = self.storage.remove_workspace(id);
        if removed.is_ok() {
            self.cancel_opening(&workspace);
            if is_open {
                self.clear_workspace();
            }
        } else if let Some(snapshot) = self.snapshot().filter(|_| is_open) {
            self.storage.save_soon(snapshot);
        }
        removed
    }

    /// Stops an opening of that workspace. One of any other goes on.
    fn cancel_opening(&mut self, workspace: &Workspace) {
        let affected = match &self.opening {
            Some(Request::Known(id)) => *id == workspace.id,
            Some(Request::Path(path)) => same_path(&path.to_string_lossy(), &workspace.path),
            None => false,
        };
        if affected {
            self.open_requests += 1;
        }
    }
}

/// Points a workspace to where its album is now.
///
/// Without `confirmed`, two things are an error: that the album holds another
/// history from an older version ([`OTHER_SESSION`]), which would be archived
/// unused when opening it, and that none of the files this one knows are there
/// ([`DIFFERENT_ALBUM`]).
pub fn relocate(
    state: &Mutex<AppState>,
    id: &WorkspaceId,
    path: &Path,
    confirmed: bool,
) -> Result<Workspace, String> {
    let folder = Folder::probe(path)?;
    let storage = Arc::clone(&lock(state)?.storage);
    let workspace = storage.workspace(id)?;
    let ensure_free = || match storage.workspace_at(&folder)? {
        Some(other) if other.id != *id => Err(ALREADY_REGISTERED.to_string()),
        _ => Ok(()),
    };
    ensure_free()?;
    if !confirmed && storage.has_foreign_session(id, &folder)? {
        return Err(OTHER_SESSION.into());
    }
    storage.flush()?;
    if !confirmed {
        let known = storage.known_files(id)?;
        if !known.is_empty() && !known.iter().any(|file| folder.path.join(file).exists()) {
            return Err(DIFFERENT_ALBUM.into());
        }
    }

    let mut guard = lock(state)?;
    ensure_free()?;
    storage.flush()?;
    // An album being opened from the old place must not finish.
    guard.cancel_opening(&workspace);
    if guard.workspace_id.as_ref() == Some(id) {
        let target = Target {
            id: id.clone(),
            folder,
            purpose: Purpose::Relocate,
        };
        open_exclusively(&mut guard, target, Duration::ZERO)?;
    } else {
        // The registry decides where the album is; the session repeats it only
        // to rebuild the registry. Hence this order.
        storage.change_workspace(id, |workspace| workspace.move_to(&folder))?;
        storage.move_session(id, &folder)?;
    }
    storage.workspace(id)
}

fn lock(state: &Mutex<AppState>) -> Result<MutexGuard<'_, AppState>, String> {
    state.lock().map_err(|error| error.to_string())
}

fn find_folder(storage: &Storage, request: &Request) -> Result<Folder, String> {
    match request {
        Request::Path(path) => Folder::probe(path),
        Request::Known(id) => Folder::probe(Path::new(&storage.workspace(id)?.path)),
    }
}

fn choose(storage: &Storage, request: &Request, folder: Folder) -> Result<Target, String> {
    let (id, purpose) = match request {
        Request::Known(id) => {
            // Another disk under the same letter is not this album.
            if storage.workspace(id)?.is_at(&folder) != Match::Same {
                return Err(UNAVAILABLE.into());
            }
            (id.clone(), Purpose::Open)
        }
        Request::Path(_) => match storage.workspace_at(&folder)? {
            Some(workspace) => (workspace.id, Purpose::Open),
            None => (storage.new_id(), Purpose::Register),
        },
    };
    Ok(Target {
        id,
        folder,
        purpose,
    })
}

fn prepare(
    storage: &Arc<Storage>,
    details: &Arc<AlbumDetails>,
    locks: &FileLocks,
    target: Target,
    patience: Duration,
) -> Result<Prepared, String> {
    // First, so that the queue finds its files where they were.
    settle_before_opening(storage, locks, &target.id, &target.folder)?;
    let mut saved = storage.read_session(&target.id, &target.folder)?;
    let state = AppState::restore(
        target.id.clone(),
        &target.folder,
        saved.session.take(),
        Arc::clone(storage),
        Arc::clone(details),
        patience,
    )?;
    Ok(Prepared {
        target,
        saved,
        state,
    })
}

fn put_in_place(current: &mut AppState, prepared: Prepared) -> Result<Outcome, String> {
    let Prepared {
        target,
        saved,
        state,
    } = prepared;
    let storage = Arc::clone(&current.storage);
    // Before replacing it, what is open has to be safe on disk.
    storage.flush()?;
    if storage.session_changed_since(&target.id, &saved)? {
        return Ok(Outcome::Stale);
    }
    // The list may have changed too: added, removed or located elsewhere.
    let still_right = match target.purpose {
        Purpose::Register => storage.workspace_at(&target.folder)?.is_none(),
        Purpose::Open => storage
            .workspaces()?
            .iter()
            .any(|entry| entry.id == target.id && entry.is_at(&target.folder) == Match::Same),
        Purpose::Relocate => true,
    };
    if !still_right {
        return Ok(Outcome::Stale);
    }

    let snapshot = state.snapshot().ok_or("Nothing to open.")?;
    let imported = storage.install_session(
        &target.id,
        &target.folder,
        &snapshot.session,
        snapshot.summary,
        saved,
    )?;
    current.replace_with(state);
    current.remember_last_folder();
    Ok(Outcome::Opened(imported))
}

/// With the state locked, so `patience` is for tests only.
fn open_exclusively(
    state: &mut AppState,
    target: Target,
    patience: Duration,
) -> Result<(), String> {
    let storage = Arc::clone(&state.storage);
    let prepared = prepare(&storage, &state.details, &state.locks, target, patience)?;
    match put_in_place(state, prepared)? {
        Outcome::Opened(imported) => {
            imported.delete();
            recovery::recover(state);
            Ok(())
        }
        // The state is ours, so only something outside the app gets here.
        Outcome::Stale => Err(crate::storage::BUSY.into()),
    }
}

/// A workspace as the window shows it.
#[derive(Debug, Clone, Serialize)]
pub struct WorkspaceInfo {
    pub id: WorkspaceId,
    pub path: String,
    pub name: String,
    pub last_opened_at: Option<String>,
    pub pinned: bool,
    pub summary: Option<SummaryInfo>,
    pub availability: Availability,
}

#[derive(Debug, Clone, Serialize)]
pub struct SummaryInfo {
    pub total: usize,
    pub pending: usize,
    pub stats: SessionStats,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Availability {
    Available,
    Unavailable,
    /// Not checked, or the disk has not answered yet.
    Unknown,
}

impl WorkspaceInfo {
    pub fn new(workspace: Workspace, availability: Availability) -> Self {
        let summary = workspace.summary.map(
            |WorkspaceSummary {
                 total,
                 pending,
                 stats,
             }| SummaryInfo {
                total,
                pending,
                stats,
            },
        );
        Self {
            id: workspace.id,
            path: workspace.path,
            name: workspace.name,
            last_opened_at: workspace.last_opened_at,
            pinned: workspace.pinned,
            summary,
            availability,
        }
    }
}

/// The list without looking at any album, for the first screen.
pub fn list_unchecked(storage: &Storage) -> Result<Vec<WorkspaceInfo>, String> {
    Ok(storage
        .workspaces()?
        .into_iter()
        .map(|workspace| WorkspaceInfo::new(workspace, Availability::Unknown))
        .collect())
}

/// The list with what is known of each folder after a short wait.
pub fn list(storage: &Storage) -> Result<Vec<WorkspaceInfo>, String> {
    let workspaces = storage.workspaces()?;
    let answers = check_all(&workspaces, AVAILABILITY_WAIT, |workspace| {
        Folder::probe(Path::new(&workspace.path))
            .is_ok_and(|folder| workspace.is_at(&folder) == Match::Same)
    });
    Ok(workspaces
        .into_iter()
        .map(|workspace| {
            let availability = answers
                .get(workspace.id.as_str())
                .copied()
                .unwrap_or(Availability::Unknown);
            WorkspaceInfo::new(workspace, availability)
        })
        .collect())
}

/// The file whose picture stands for the folder: its first photo by name, or
/// its first video. Only looks at the names in the folder itself.
pub fn cover(storage: &Storage, id: &WorkspaceId) -> Result<Option<MediaItem>, String> {
    let workspace = storage.workspace(id)?;
    // One that went away has no cover, which its availability already explains.
    let Ok(entries) = std::fs::read_dir(&workspace.path) else {
        return Ok(None);
    };
    let first = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| {
            let path = entry.path();
            let extension = path.extension()?.to_str()?;
            let is_video = is_video_extension(extension);
            is_media_extension(extension).then_some((is_video, entry.file_name(), path))
        })
        .min();
    Ok(first.map(|(_, _, path)| build_media_item_from_paths(&[path.to_string_lossy().into()])))
}

/// One thread per folder, because one that is out of reach can block for
/// minutes. While it does, asking again does not start another.
fn check_all(
    workspaces: &[Workspace],
    wait: Duration,
    is_available: fn(&Workspace) -> bool,
) -> HashMap<String, Availability> {
    // By identifier: two memory cards can share a path.
    static BLOCKED: Mutex<Option<HashSet<String>>> = Mutex::new(None);
    let blocked = || BLOCKED.lock().unwrap_or_else(PoisonError::into_inner);

    let (sender, receiver) = channel();
    let mut waiting = 0;
    for workspace in workspaces {
        let id = workspace.id.as_str().to_string();
        if !blocked().get_or_insert_default().insert(id.clone()) {
            continue;
        }
        waiting += 1;
        let (sender, workspace) = (sender.clone(), workspace.clone());
        std::thread::spawn(move || {
            let availability = if is_available(&workspace) {
                Availability::Available
            } else {
                Availability::Unavailable
            };
            blocked().get_or_insert_default().remove(&id);
            let _ = sender.send((id, availability));
        });
    }

    let deadline = Instant::now() + wait;
    let mut answers = HashMap::new();
    while answers.len() < waiting {
        match receiver.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok((id, availability)) => {
                answers.insert(id, availability);
            }
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => break,
        }
    }
    answers
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn album(parent: &Path, name: &str) -> PathBuf {
        let album = parent.join(name);
        fs::create_dir_all(&album).unwrap();
        for file in ["a.jpg", "b.jpg", "c.jpg"] {
            fs::write(album.join(file), file).unwrap();
        }
        album
    }

    /// Everything [`open`] does before it needs the state again.
    fn read_ahead(state: &AppState, path: &Path) -> Prepared {
        let request = Request::Path(path.to_path_buf());
        let folder = find_folder(&state.storage, &request).unwrap();
        state.storage.flush().unwrap();
        let target = choose(&state.storage, &request, folder).unwrap();
        prepare(
            &state.storage,
            &state.details,
            &state.locks,
            target,
            DETAILS_WAIT,
        )
        .unwrap()
    }

    #[test]
    fn work_done_while_the_same_album_was_being_read_is_not_lost() {
        let dir = tempfile::tempdir().unwrap();
        let first = album(dir.path(), "first");
        let mut state = AppState::new(dir.path().join("data"));
        state.open_folder(first.clone()).unwrap();

        let slow = read_ahead(&state, &first);
        state.trash_current().unwrap();
        assert!(matches!(put_in_place(&mut state, slow), Ok(Outcome::Stale)));
        assert_eq!(state.undo_stack.len(), 1);

        let slow = read_ahead(&state, &first);
        state.skip(1).unwrap();
        assert!(matches!(put_in_place(&mut state, slow), Ok(Outcome::Stale)));
    }

    #[test]
    fn a_folder_registered_or_removed_meanwhile_is_looked_up_again() {
        let dir = tempfile::tempdir().unwrap();
        let first = album(dir.path(), "first");
        let mut state = AppState::new(dir.path().join("data"));

        let slow = read_ahead(&state, &first);
        let added = state
            .storage
            .add_workspace(&Folder::probe(&first).unwrap())
            .unwrap();
        assert!(matches!(put_in_place(&mut state, slow), Ok(Outcome::Stale)));

        let slow = read_ahead(&state, &first);
        state.remove_workspace(&added.id, false).unwrap();
        assert!(matches!(put_in_place(&mut state, slow), Ok(Outcome::Stale)));
    }

    #[test]
    fn the_cover_is_the_first_photo_or_else_the_first_video() {
        let dir = tempfile::tempdir().unwrap();
        let storage = Storage::new(dir.path().join("data"));
        let path = dir.path().join("album");
        fs::create_dir_all(path.join("0.jpg")).unwrap();
        let id = storage
            .add_workspace(&Folder::probe(&path).unwrap())
            .unwrap()
            .id;
        let name = || cover(&storage, &id).unwrap().map(|item| item.file_name);

        fs::write(path.join("0.txt"), "text").unwrap();
        assert_eq!(name(), None);
        fs::write(path.join("a.mp4"), "video").unwrap();
        assert_eq!(name().as_deref(), Some("a.mp4"));
        fs::write(path.join("c.jpg"), "photo").unwrap();
        fs::write(path.join("b.HEIC"), "photo").unwrap();
        assert_eq!(name().as_deref(), Some("b.HEIC"));

        fs::rename(&path, dir.path().join("moved")).unwrap();
        assert_eq!(name(), None);
    }

    #[test]
    fn a_disk_that_does_not_answer_does_not_hold_up_the_list() {
        let dir = tempfile::tempdir().unwrap();
        let storage = Storage::new(dir.path().join("data"));
        let workspaces: Vec<Workspace> = ["here", "gone", "asleep"]
            .iter()
            .map(|name| Folder::probe(&album(dir.path(), name)).unwrap())
            .map(|folder| storage.add_workspace(&folder).unwrap())
            .collect();
        let is_available = |workspace: &Workspace| match workspace.name.as_str() {
            "asleep" => {
                std::thread::sleep(Duration::from_secs(5));
                true
            }
            name => name == "here",
        };

        let started = Instant::now();
        let first = check_all(&workspaces, Duration::from_millis(500), is_available);
        // The thread still waiting for that disk is not joined by another.
        let second = check_all(&workspaces, Duration::from_millis(500), is_available);
        assert!(started.elapsed() < Duration::from_secs(4));
        for answers in [first, second] {
            assert_eq!(
                answers.get(workspaces[0].id.as_str()),
                Some(&Availability::Available)
            );
            assert_eq!(
                answers.get(workspaces[1].id.as_str()),
                Some(&Availability::Unavailable)
            );
            assert_eq!(answers.get(workspaces[2].id.as_str()), None);
        }
    }
}
