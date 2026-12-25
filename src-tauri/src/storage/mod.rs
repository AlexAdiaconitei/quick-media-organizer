//! Everything the app remembers between runs, in one place:
//!
//! ```text
//! <data>/settings.json                 preferences
//! <data>/workspaces.json               the folders worked on
//! <data>/workspaces/<id>/session.json  queue position, undo and counters
//! <data>/workspaces/<id>/block.json    files being moved together: see `block`
//! <data>/workspaces/<id>/imported/     sessions found inside the album
//! <data>/workspaces/<id>/edits/       cuts that were not exported: see `edits`
//! <data>/edits/                        same, of videos outside every workspace
//! <data>/app.lock                      held while the app runs: see `instance`
//! ```
//!
//! Nothing is written inside the user's albums. See [`json`] for how a file is
//! kept from being lost.

mod edits;
pub mod folder;
pub mod json;
mod notices;
mod paths;
mod registry;
mod sessions;
mod settings;
mod writer;

pub use edits::{OpenedEdit, VideoEdit};
pub use folder::{Folder, Identity, Match};
pub use notices::{Notice, Notices};
pub use paths::{is_inside, rebase, same_path, to_absolute, to_relative};
pub use registry::{Workspace, WorkspaceSummary};
pub use sessions::{ImportedFiles, SavedSession};
pub use writer::Snapshot;

use serde::{Deserialize, Deserializer, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;

// Errors are keys of the UI's message table.
pub const UNAVAILABLE: &str = "storage.unavailable";
pub const UNREADABLE: &str = "storage.unreadable";
pub const NEWER_VERSION: &str = "storage.newerVersion";
pub const SAVE_FAILED: &str = "storage.saveFailed";
pub const UNKNOWN_WORKSPACE: &str = "storage.unknownWorkspace";
pub const BUSY: &str = "storage.busy";
pub const ALREADY_REGISTERED: &str = "storage.alreadyRegistered";
pub const CLOSED_SESSION_CORRUPT: &str = "storage.closedSessionCorrupt";
/// Of a workspace that was going to be removed or located elsewhere.
pub const UNFINISHED_JOBS: &str = "storage.unfinishedJobs";
/// These ask before going on: see `workspaces::relocate` and
/// `AppState::remove_workspace`.
pub const DIFFERENT_ALBUM: &str = "storage.differentAlbum";
pub const UNUSED_SESSION: &str = "storage.unusedSession";
pub const OTHER_SESSION: &str = "storage.otherSession";

pub struct Storage {
    data_dir: PathBuf,
    pub notices: Notices,
    /// Held while `workspaces.json` is read, changed and written.
    registry: Mutex<()>,
    /// Held while the files of an album are moved together, or put back.
    pub blocks: Mutex<()>,
    queue: Mutex<writer::Queue>,
    settings_out_of_reach: AtomicBool,
}

impl Storage {
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            data_dir,
            notices: Notices::default(),
            registry: Mutex::default(),
            blocks: Mutex::default(),
            queue: Mutex::default(),
            settings_out_of_reach: AtomicBool::new(false),
        }
    }

    pub fn new_id(&self) -> WorkspaceId {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        loop {
            let id = WorkspaceId(format!(
                "{:x}-{:x}-{:x}",
                chrono::Utc::now().timestamp_micros(),
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
            if !self.workspace_dir(&id).exists() {
                return id;
            }
        }
    }

    /// The user has to know, but there is no command to fail.
    fn report_failure(&self, error: &str) {
        eprintln!("[QMO] Could not save: {error}");
        let key = if error == NEWER_VERSION {
            NEWER_VERSION
        } else {
            SAVE_FAILED
        };
        self.notices.add(key, &[("detail", error.to_string())]);
    }
}

/// The language the user chose, for what has to be said before anything else
/// is loaded. Reads and nothing more.
pub fn saved_locale(data_dir: &Path) -> Option<String> {
    let bytes = std::fs::read(data_dir.join(settings::SETTINGS_FILE)).ok()?;
    let settings: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    Some(settings["locale"].as_str()?.to_string())
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// Names a folder that gets deleted with its workspace, so it can only ever be
/// a plain name: a damaged registry must not point `remove` anywhere else.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WorkspaceId(String);

impl WorkspaceId {
    pub fn parse(text: &str) -> Option<Self> {
        let valid = !text.is_empty()
            && text.len() <= 64
            && text
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '-');
        valid.then(|| Self(text.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for WorkspaceId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).ok_or_else(|| serde::de::Error::custom("invalid workspace id"))
    }
}
