//! `workspaces.json`: the folders the user has worked on.
//!
//! It is read again before every change: the file is small, and there is no
//! second copy in memory to keep in step.

use super::folder::{compare, name_of, Folder, Identity, Match};
use super::json::{self, Parsed, SCHEMA_VERSION};
use super::{sessions, Storage, WorkspaceId, NEWER_VERSION, UNKNOWN_WORKSPACE, UNREADABLE};
use crate::models::{SessionData, SessionStats};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::PoisonError;

const REGISTRY_FILE: &str = "workspaces.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Workspace {
    pub id: WorkspaceId,
    pub path: String,
    pub name: String,
    #[serde(default)]
    pub added_at: Option<String>,
    /// RFC 3339, UTC. `None` until it is opened for the first time.
    #[serde(default)]
    pub last_opened_at: Option<String>,
    #[serde(default)]
    pub pinned: bool,
    /// `None` until it is opened for the first time.
    #[serde(default)]
    pub summary: Option<WorkspaceSummary>,
    #[serde(default)]
    pub identity: Identity,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceSummary {
    /// Photos and videos in the queue, processed ones included.
    pub total: usize,
    pub pending: usize,
    pub stats: SessionStats,
}

#[derive(Serialize, Deserialize)]
struct Registry {
    schema_version: u32,
    workspaces: Vec<Workspace>,
}

/// All that is taken from the session of a later version.
#[derive(Deserialize)]
struct NewerSession {
    folder_path: String,
    #[serde(default)]
    identity: Identity,
}

impl Workspace {
    fn new(id: WorkspaceId, path: &Path) -> Self {
        Self {
            id,
            path: path.to_string_lossy().to_string(),
            name: name_of(path),
            added_at: Some(super::now()),
            last_opened_at: None,
            pinned: false,
            summary: None,
            identity: Identity::default(),
        }
    }

    pub fn is_at(&self, folder: &Folder) -> Match {
        compare(&self.path, &self.identity, folder)
    }

    /// A blank name brings back the folder's own.
    pub fn rename(&mut self, name: &str) {
        self.name = match name.trim() {
            "" => name_of(Path::new(&self.path)),
            name => name.to_string(),
        };
    }

    pub fn move_to(&mut self, folder: &Folder) {
        self.path = folder.path.to_string_lossy().to_string();
        self.identity = folder.identity.clone();
    }
}

impl Storage {
    /// Pinned first, then the most recently opened.
    pub fn workspaces(&self) -> Result<Vec<Workspace>, String> {
        let _turn = self.registry.lock().unwrap_or_else(PoisonError::into_inner);
        let mut workspaces = self.read_registry()?;
        workspaces.sort_by(|left, right| {
            (right.pinned, &right.last_opened_at).cmp(&(left.pinned, &left.last_opened_at))
        });
        Ok(workspaces)
    }

    pub fn workspace(&self, id: &WorkspaceId) -> Result<Workspace, String> {
        self.workspaces()?
            .into_iter()
            .find(|workspace| workspace.id == *id)
            .ok_or_else(|| UNKNOWN_WORKSPACE.into())
    }

    /// The workspace registered for that folder, however its path is spelled.
    pub fn workspace_at(&self, folder: &Folder) -> Result<Option<Workspace>, String> {
        Ok(self
            .workspaces()?
            .into_iter()
            .find(|workspace| workspace.is_at(folder) == Match::Same))
    }

    /// Registers the folder, or returns the workspace it already has.
    pub fn add_workspace(&self, folder: &Folder) -> Result<Workspace, String> {
        if let Some(known) = self.workspace_at(folder)? {
            return Ok(known);
        }
        let mut added = Workspace::new(self.new_id(), &folder.path);
        added.move_to(folder);
        self.change_registry(|workspaces| {
            workspaces.push(added.clone());
            Ok(added)
        })
    }

    /// Changes one entry and returns it. Nothing is written if `change` fails.
    pub fn change_workspace(
        &self,
        id: &WorkspaceId,
        change: impl FnOnce(&mut Workspace),
    ) -> Result<Workspace, String> {
        self.change_registry(|workspaces| {
            let workspace = workspaces
                .iter_mut()
                .find(|workspace| workspace.id == *id)
                .ok_or(UNKNOWN_WORKSPACE)?;
            change(workspace);
            Ok(workspace.clone())
        })
    }

    /// Records that the workspace was opened, adding it if it is new.
    pub(super) fn record_open(
        &self,
        id: &WorkspaceId,
        folder: &Folder,
        summary: WorkspaceSummary,
    ) -> Result<(), String> {
        self.change_registry(|workspaces| {
            let position = workspaces.iter().position(|entry| entry.id == *id);
            let position = position.unwrap_or_else(|| {
                workspaces.push(Workspace::new(id.clone(), &folder.path));
                workspaces.len() - 1
            });
            let workspace = &mut workspaces[position];
            workspace.move_to(folder);
            workspace.last_opened_at = Some(super::now());
            workspace.summary = Some(summary);
            Ok(())
        })
    }

    /// Drops the entry and the session. The album is not touched.
    pub fn remove_workspace(&self, id: &WorkspaceId) -> Result<(), String> {
        self.change_registry(|workspaces| {
            let count = workspaces.len();
            workspaces.retain(|workspace| workspace.id != *id);
            if workspaces.len() == count {
                return Err(UNKNOWN_WORKSPACE.into());
            }
            Ok(())
        })?;
        let dir = self.workspace_dir(id);
        match fs::remove_dir_all(&dir) {
            Err(error) if dir.exists() => {
                self.notices
                    .add("storage.leftovers", &[("path", dir.display().to_string())]);
                eprintln!("[QMO] Could not delete {}: {error}", dir.display());
            }
            _ => {}
        }
        Ok(())
    }

    /// Fills the registry the first time this version runs. Folders are not
    /// looked at: a disconnected disk must not hold up the start.
    pub fn prepare_registry(&self, last_folder: Option<&str>) {
        if self.data_dir.join(REGISTRY_FILE).exists() {
            // Only to say so now if it cannot be used.
            if let Err(error) = self.workspaces() {
                self.report_failure(&error);
            }
            return;
        }
        let prepared = self.change_registry(|workspaces| {
            if let Some(path) = last_folder.filter(|path| !path.is_empty()) {
                let folder = Folder {
                    path: PathBuf::from(path),
                    identity: Identity::default(),
                };
                if !workspaces
                    .iter()
                    .any(|entry| entry.is_at(&folder) == Match::Same)
                {
                    workspaces.push(Workspace::new(self.new_id(), &folder.path));
                }
            }
            Ok(())
        });
        if let Err(error) = prepared {
            self.report_failure(&error);
        }
    }

    fn change_registry<T>(
        &self,
        change: impl FnOnce(&mut Vec<Workspace>) -> Result<T, String>,
    ) -> Result<T, String> {
        let _turn = self.registry.lock().unwrap_or_else(PoisonError::into_inner);
        let mut workspaces = self.read_registry()?;
        let result = change(&mut workspaces)?;
        json::write_versioned(
            &self.data_dir.join(REGISTRY_FILE),
            &Registry {
                schema_version: SCHEMA_VERSION,
                workspaces,
            },
        )?;
        Ok(result)
    }

    fn read_registry(&self) -> Result<Vec<Workspace>, String> {
        let path = self.data_dir.join(REGISTRY_FILE);
        let Some(bytes) = json::read_bytes(&path)? else {
            return self.rebuild_registry();
        };
        match json::parse::<Registry>(&bytes) {
            Parsed::Ready(registry) => Ok(registry.workspaces),
            Parsed::Newer => Err(NEWER_VERSION.into()),
            Parsed::Corrupt => {
                json::set_aside(&path)?;
                self.notices.add("storage.registryCorrupt", &[]);
                self.rebuild_registry()
            }
        }
    }

    /// Every session knows its folder, so losing the registry costs the names
    /// and pins but never the history.
    ///
    /// One that cannot be read now is an error: leaving it out would forget it
    /// for good as soon as the rebuilt registry is saved.
    fn rebuild_registry(&self) -> Result<Vec<Workspace>, String> {
        let unreadable = |error: std::io::Error| {
            eprintln!("[QMO] Could not list the sessions: {error}");
            UNREADABLE.to_string()
        };
        let entries = match fs::read_dir(self.data_dir.join(sessions::WORKSPACES_DIR)) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(unreadable(error)),
        };
        let mut workspaces = Vec::new();
        for entry in entries {
            let name = entry.map_err(unreadable)?.file_name();
            let Some(id) = name.to_str().and_then(WorkspaceId::parse) else {
                continue;
            };
            let Some(bytes) = json::read_bytes(&self.session_file(&id))? else {
                continue;
            };
            match json::parse::<SessionData>(&bytes) {
                Parsed::Ready(session) => {
                    let mut workspace = Workspace::new(id, Path::new(&session.folder_path));
                    workspace.last_opened_at = session.saved_at;
                    workspace.identity = session.identity;
                    workspaces.push(workspace);
                }
                Parsed::Newer => {
                    // It is listed if it says where its album is, and opening
                    // it explains why it cannot be used. The file stays.
                    let header = serde_json::from_slice::<NewerSession>(&bytes).ok();
                    let name = header.as_ref().map(|header| header.folder_path.as_str());
                    let name = name.unwrap_or(id.as_str()).to_string();
                    self.notices
                        .add("storage.newerSessionKept", &[("path", name)]);
                    if let Some(header) = header {
                        let mut workspace = Workspace::new(id, Path::new(&header.folder_path));
                        workspace.identity = header.identity;
                        workspaces.push(workspace);
                    }
                }
                // Without its folder there is nothing to list. The file stays.
                Parsed::Corrupt => self.notices.add("storage.sessionCorrupt", &[]),
            }
        }
        Ok(workspaces)
    }
}
