//! What a block is going to do, on disk while it lasts.

use crate::cut::Fingerprint;
use crate::fs_util::{remove_file, while_held};
use crate::storage::json::{self, Parsed, SCHEMA_VERSION};
use crate::storage::{to_absolute, to_relative, Storage, WorkspaceId, NEWER_VERSION};
use serde::{Deserialize, Serialize};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Stage {
    Parking,
    Placing,
}

#[derive(Debug, Clone)]
pub(super) struct NotedMove {
    pub from: PathBuf,
    pub to: PathBuf,
    /// Where it waits for its new name, if a file of the block has it.
    pub parked: Option<PathBuf>,
    /// As it was. Moving it does not change that.
    pub file: Fingerprint,
}

impl NotedMove {
    /// Whether this very file is there, and not another one with its name.
    pub fn is_at(&self, path: &Path) -> bool {
        self.file.matches_moved(path)
    }

    pub fn remain_at(&self, place: &Path) -> (PathBuf, PathBuf) {
        (place.to_path_buf(), self.from.clone())
    }
}

#[derive(Debug, Clone)]
pub(super) struct Note {
    pub id: String,
    pub stage: Stage,
    pub moves: Vec<NotedMove>,
    /// Folders that did not exist, the outer ones first.
    pub created: Vec<PathBuf>,
}

/// The note as it is stored, with its paths relative to the album: it can be
/// connected again with another drive letter.
#[derive(Serialize, Deserialize)]
struct Stored {
    schema_version: u32,
    id: String,
    stage: Stage,
    moves: Vec<StoredMove>,
    created: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct StoredMove {
    from: String,
    to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parked: Option<String>,
    file: Fingerprint,
}

/// Where the note of the blocks of an album is.
pub struct Ledger {
    file: PathBuf,
    album: PathBuf,
    storage: Arc<Storage>,
}

impl Ledger {
    pub fn new(storage: &Arc<Storage>, id: &WorkspaceId, album: &Path) -> Self {
        Self {
            file: storage.block_file(id),
            album: album.to_path_buf(),
            storage: Arc::clone(storage),
        }
    }

    /// Whether a block is not settled.
    pub fn is_open(&self) -> bool {
        self.file.exists()
    }

    pub(super) fn write(&self, note: &Note) -> Result<(), String> {
        let album = self.album.to_string_lossy();
        let relative = |path: &Path| {
            let path = path.to_string_lossy();
            to_relative(&album, &path).unwrap_or_else(|| path.into_owned())
        };
        let stored = Stored {
            schema_version: SCHEMA_VERSION,
            id: note.id.clone(),
            stage: note.stage,
            moves: note
                .moves
                .iter()
                .map(|file| StoredMove {
                    from: relative(&file.from),
                    to: relative(&file.to),
                    parked: file.parked.as_deref().map(relative),
                    file: file.file,
                })
                .collect(),
            created: note.created.iter().map(|path| relative(path)).collect(),
        };
        json::write_versioned(&self.file, &stored)
            .map(drop)
            .inspect_err(|error| eprintln!("[QMO] Could not note a block: {error}"))
    }

    /// One that cannot be understood is set aside: the files that it left
    /// under a temporary name are offered to the user like any other.
    pub(super) fn read(&self) -> Result<Option<Note>, String> {
        let Some(bytes) = json::read_bytes(&self.file)? else {
            return Ok(None);
        };
        let stored = match json::parse::<Stored>(&bytes) {
            Parsed::Ready(stored) => stored,
            Parsed::Newer => return Err(NEWER_VERSION.into()),
            Parsed::Corrupt => {
                json::set_aside(&self.file)?;
                self.storage.notices.add("storage.blockUnclear", &[]);
                return Ok(None);
            }
        };
        let absolute = |path: &str| PathBuf::from(to_absolute(&self.album, path));
        Ok(Some(Note {
            id: stored.id,
            stage: stored.stage,
            moves: stored
                .moves
                .iter()
                .map(|file| NotedMove {
                    from: absolute(&file.from),
                    to: absolute(&file.to),
                    parked: file.parked.as_deref().map(absolute),
                    file: file.file,
                })
                .collect(),
            created: stored.created.iter().map(|path| absolute(path)).collect(),
        }))
    }

    /// Once the session knows how the block ended. `false` if the note is
    /// still there: no other block can start until it goes.
    pub fn forget(&self) -> bool {
        let is_held = |error: &std::io::Error| error.kind() != ErrorKind::NotFound;
        while_held(is_held, || remove_file(&self.file)).is_ok() || !self.file.exists()
    }
}
