//! `workspaces/<id>/session.json`, and moving there the sessions that older
//! versions left inside the album.

use super::folder::Folder;
use super::json::{self, Parsed};
use super::paths::{is_windows_path, relative_session, session_at};
use super::registry::WorkspaceSummary;
use super::{Storage, WorkspaceId, CLOSED_SESSION_CORRUPT, NEWER_VERSION, UNREADABLE};
use crate::models::{SessionData, UndoAction};
use crate::path_util::{APP_FOLDER_NAME, LEGACY_APP_FOLDER_NAME};
use std::fs;
use std::path::{Path, PathBuf};

pub(super) const WORKSPACES_DIR: &str = "workspaces";
const SESSION_FILE: &str = "session.json";
const BLOCK_FILE: &str = "block.json";
/// Untouched copies of what was found in the album.
const IMPORTED_DIR: &str = "imported";
/// Marks the copies whose history the workspace never took over.
const UNUSED_SUFFIX: &str = ".unused.json";

/// A workspace's saved state, read but not yet in use.
pub struct SavedSession {
    pub session: Option<SessionData>,
    /// The file as it was read, to notice later that it changed meanwhile.
    contents: Option<Vec<u8>>,
    legacy: Vec<LegacyFile>,
}

/// A `session.json` inside the album. Versions up to 0.2.0 kept it in
/// `.quick-media-organizer/`, and before that in `.quick-photo-organizer/`.
struct LegacyFile {
    path: PathBuf,
    contents: Vec<u8>,
    archive_name: &'static str,
    /// The workspace goes on from this one. Any other is only archived, and
    /// has to be mentioned before it is deleted with the workspace.
    in_use: bool,
}

/// Album files that are safe in the app's folder and can be deleted. Doing so
/// reaches the album's disk, so it waits until nothing is locked.
#[must_use]
pub struct ImportedFiles(Vec<LegacyFile>);

impl Storage {
    /// Every saved history is in here.
    pub fn workspaces_dir(&self) -> PathBuf {
        self.data_dir.join(WORKSPACES_DIR)
    }

    pub(super) fn workspace_dir(&self, id: &WorkspaceId) -> PathBuf {
        self.workspaces_dir().join(id.as_str())
    }

    pub(super) fn session_file(&self, id: &WorkspaceId) -> PathBuf {
        self.workspace_dir(id).join(SESSION_FILE)
    }

    pub fn block_file(&self, id: &WorkspaceId) -> PathBuf {
        self.workspace_dir(id).join(BLOCK_FILE)
    }

    /// What the session of `id` says of the last block. The rest of it does
    /// not have to be right: opening the album will tell.
    pub fn last_block(&self, id: &WorkspaceId) -> Result<Option<String>, String> {
        let Some(bytes) = json::read_bytes(&self.session_file(id))? else {
            return Ok(None);
        };
        match json::parse::<SessionData>(&bytes) {
            Parsed::Ready(session) => Ok(session.last_block),
            Parsed::Newer => Err(NEWER_VERSION.into()),
            Parsed::Corrupt => Ok(None),
        }
    }

    /// Reads the session of `id` for the album at `folder`. The album only
    /// gets a say while the app has no session of its own for it.
    pub fn read_session(&self, id: &WorkspaceId, folder: &Folder) -> Result<SavedSession, String> {
        let path = self.session_file(id);
        let mut contents = json::read_bytes(&path)?;
        let mut session = None;
        if let Some(bytes) = &contents {
            match json::parse::<SessionData>(bytes) {
                Parsed::Ready(stored) => session = Some(stored),
                Parsed::Newer => return Err(NEWER_VERSION.into()),
                Parsed::Corrupt => {
                    json::set_aside(&path)?;
                    self.notices.add("storage.sessionCorrupt", &[]);
                    contents = None;
                }
            }
        }

        let mut legacy = find_legacy(&folder.path)?;
        if session.is_none() {
            for file in &mut legacy {
                match json::parse::<SessionData>(&file.contents) {
                    Parsed::Ready(stored) => {
                        session = Some(stored);
                        file.in_use = true;
                        break;
                    }
                    Parsed::Newer => return Err(NEWER_VERSION.into()),
                    // Archived like the others, so nothing is lost.
                    Parsed::Corrupt => self.notices.add("storage.sessionCorrupt", &[]),
                }
            }
        } else if legacy.iter().any(|file| !self.is_archived(id, file)) {
            // An older version of the app was used after the import.
            self.notices.add("storage.legacySessionKept", &[]);
        }

        Ok(SavedSession {
            session: session.map(|stored| session_at(&folder.path, &stored)),
            contents,
            legacy,
        })
    }

    pub fn session_changed_since(
        &self,
        id: &WorkspaceId,
        saved: &SavedSession,
    ) -> Result<bool, String> {
        Ok(json::read_bytes(&self.session_file(id))? != saved.contents)
    }

    /// Makes `session` the one of workspace `id` and registers the folder.
    /// Until this returns, what the album held is still there; whatever the
    /// point of failure, doing it again gives the same result.
    pub fn install_session(
        &self,
        id: &WorkspaceId,
        folder: &Folder,
        session: &SessionData,
        summary: WorkspaceSummary,
        saved: SavedSession,
    ) -> Result<ImportedFiles, String> {
        let is_new = !self.workspace_dir(id).exists();
        let installed = saved
            .legacy
            .iter()
            .try_for_each(|file| self.archive(id, file))
            .and_then(|()| self.write_session(id, session))
            .and_then(|written| {
                // Read back before anything is deleted from the album.
                let stored = json::read_bytes(&self.session_file(id))?;
                let valid = stored.as_ref() == Some(&written)
                    && matches!(json::parse::<SessionData>(&written), Parsed::Ready(_));
                valid
                    .then_some(())
                    .ok_or_else(|| "The saved session does not match.".to_string())
            })
            .and_then(|()| self.record_open(id, folder, summary));
        if let Err(error) = installed {
            if is_new {
                let _ = fs::remove_dir_all(self.workspace_dir(id));
            }
            return Err(error);
        }
        Ok(ImportedFiles(saved.legacy))
    }

    pub(super) fn write_session(
        &self,
        id: &WorkspaceId,
        session: &SessionData,
    ) -> Result<Vec<u8>, String> {
        let mut stored = relative_session(session);
        stored.schema_version = json::SCHEMA_VERSION;
        stored.saved_at = Some(super::now());
        json::write_versioned(&self.session_file(id), &stored)
    }

    /// Tells the session of a workspace that is not open where its album is
    /// now. Its other paths are relative and stay as they are.
    pub fn move_session(&self, id: &WorkspaceId, folder: &Folder) -> Result<(), String> {
        let path = self.session_file(id);
        let Some(bytes) = json::read_bytes(&path)? else {
            return Ok(());
        };
        match json::parse::<SessionData>(&bytes) {
            Parsed::Ready(mut stored) => {
                stored.folder_path = folder.path.to_string_lossy().to_string();
                stored.identity = folder.identity.clone();
                json::write_versioned(&path, &stored).map(drop)
            }
            Parsed::Newer => Err(NEWER_VERSION.into()),
            // Opening it sets it aside and tells the user.
            Parsed::Corrupt => Ok(()),
        }
    }

    fn archive(&self, id: &WorkspaceId, file: &LegacyFile) -> Result<(), String> {
        if self.is_archived(id, file) {
            return Ok(());
        }
        let target = self
            .archive_names(id, file)
            .find(|path| !path.exists())
            .ok_or("No free name for the imported session.")?;
        json::write_atomically(&target, &file.contents)?;
        if json::read_bytes(&target)?.as_ref() != Some(&file.contents) {
            return Err("The imported session does not match.".into());
        }
        Ok(())
    }

    fn is_archived(&self, id: &WorkspaceId, file: &LegacyFile) -> bool {
        self.archived(id)
            .iter()
            .any(|path| fs::read(path).is_ok_and(|contents| contents == file.contents))
    }

    fn archived(&self, id: &WorkspaceId) -> Vec<PathBuf> {
        fs::read_dir(self.workspace_dir(id).join(IMPORTED_DIR))
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .collect()
    }

    /// Whether removing the workspace would delete a history that never became
    /// its own: an older version of the app was used after the import.
    pub fn has_unused_session(&self, id: &WorkspaceId) -> bool {
        self.archived(id)
            .iter()
            .any(|path| path.to_string_lossy().ends_with(UNUSED_SUFFIX))
    }

    /// Whether the album at `folder` holds a history that workspace `id` would
    /// archive without using it. While it has none of its own, it would go on
    /// from that one.
    pub fn has_foreign_session(&self, id: &WorkspaceId, folder: &Folder) -> Result<bool, String> {
        if json::read_bytes(&self.session_file(id))?.is_none() {
            return Ok(false);
        }
        Ok(find_legacy(&folder.path)?
            .iter()
            .any(|file| !self.is_archived(id, file)))
    }

    /// Files the session of `id` mentions, relative to the album.
    pub fn known_files(&self, id: &WorkspaceId) -> Result<Vec<String>, String> {
        let Some(bytes) = json::read_bytes(&self.session_file(id))? else {
            return Ok(Vec::new());
        };
        let session = match json::parse::<SessionData>(&bytes) {
            Parsed::Ready(session) => session,
            Parsed::Newer => return Err(NEWER_VERSION.into()),
            // Opening it sets it aside and tells the user.
            Parsed::Corrupt => return Ok(Vec::new()),
        };
        Ok(mentioned_files(session))
    }

    /// Changes the session of a workspace that is not open, with absolute
    /// paths as in memory. The album does not have to be there. A damaged
    /// session is only replaced when its album is opened.
    pub fn change_session(
        &self,
        id: &WorkspaceId,
        change: impl FnOnce(&mut SessionData),
    ) -> Result<(), String> {
        let bytes = json::read_bytes(&self.session_file(id))?.ok_or(UNREADABLE)?;
        let stored = match json::parse::<SessionData>(&bytes) {
            Parsed::Ready(stored) => stored,
            Parsed::Newer => return Err(NEWER_VERSION.into()),
            Parsed::Corrupt => return Err(CLOSED_SESSION_CORRUPT.into()),
        };
        let mut session = session_at(Path::new(&stored.folder_path), &stored);
        change(&mut session);
        self.write_session(id, &session).map(drop)
    }

    fn archive_names(&self, id: &WorkspaceId, file: &LegacyFile) -> impl Iterator<Item = PathBuf> {
        let dir = self.workspace_dir(id).join(IMPORTED_DIR);
        let extension = match json::parse::<SessionData>(&file.contents) {
            Parsed::Corrupt => ".json.corrupt",
            _ if file.in_use => ".json",
            _ => UNUSED_SUFFIX,
        };
        let name = file.archive_name;
        (1..).map(move |number| dir.join(format!("{name}-{number}{extension}")))
    }
}

fn mentioned_files(session: SessionData) -> Vec<String> {
    let moved = session.undo_stack.iter().flat_map(|action| {
        let (UndoAction::Rename { moves, .. }
        | UndoAction::Trash { moves, .. }
        | UndoAction::MoveToFolder { moves, .. }
        | UndoAction::LegacyFlattenToRoot { moves, .. }
        | UndoAction::TrimVideo { moves, .. }
        | UndoAction::Block { moves, .. }
        | UndoAction::ConvertMedia { moves, .. }) = action;
        moves
            .iter()
            .flat_map(|pair| [pair.from.clone(), pair.to.clone()])
    });
    moved
        .chain(session.current_item_paths)
        .chain(session.processed_paths)
        // Files outside the album say nothing about it.
        .filter(|path| !Path::new(path).is_absolute() && !is_windows_path(path))
        .collect()
}

/// Newest format first: 0.2.0 only looked at the older folder when the newer
/// one had nothing it could read.
fn find_legacy(album: &Path) -> Result<Vec<LegacyFile>, String> {
    let mut found = Vec::new();
    for (folder, archive_name) in [
        (APP_FOLDER_NAME, "quick-media-organizer"),
        (LEGACY_APP_FOLDER_NAME, "quick-photo-organizer"),
    ] {
        let path = album.join(folder).join(SESSION_FILE);
        if let Some(contents) = json::read_bytes(&path)? {
            found.push(LegacyFile {
                path,
                contents,
                archive_name,
                in_use: false,
            });
        }
    }
    Ok(found)
}

impl ImportedFiles {
    /// Best effort: on a read-only album they stay, and are recognised as
    /// already imported the next time.
    pub fn delete(self) {
        for file in self.0 {
            // An older version of the app may have saved again meanwhile.
            if !fs::read(&file.path).is_ok_and(|contents| contents == file.contents) {
                continue;
            }
            if fs::remove_file(&file.path).is_err() {
                continue;
            }
            let _ = fs::remove_file(file.path.with_extension("tmp"));
            if let Some(dir) = file.path.parent() {
                // Only succeeds when empty: backups used by the history stay.
                let _ = fs::remove_dir(dir);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_old_session_that_was_saved_again_meanwhile_is_not_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(APP_FOLDER_NAME).join(SESSION_FILE);
        fs::create_dir(path.parent().unwrap()).unwrap();
        fs::write(&path, "read").unwrap();
        let imported = || ImportedFiles(find_legacy(dir.path()).unwrap());

        let stale = imported();
        fs::write(&path, "saved again").unwrap();
        stale.delete();
        assert_eq!(fs::read_to_string(&path).unwrap(), "saved again");
        imported().delete();
        assert!(!path.exists());
    }
}
