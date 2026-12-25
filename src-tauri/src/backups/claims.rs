//! Who still needs a file: a saved history or a job that has not finished.
//!
//! Both are read as plain JSON, whatever their version and the folder they
//! name. Taking for needed a file that is not only costs its space.

use super::{name_of, stamp};
use crate::path_util::{APP_FOLDER_NAME, LEGACY_APP_FOLDER_NAME};
use crate::state::AppState;
use crate::storage::{is_inside, json, same_path, Storage, UNREADABLE};
use serde_json::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// The checkpoints of batch jobs, one folder per version of the app.
const JOB_FOLDERS: [&str; 2] = ["batch-jobs", "jobs"];

fn for_each_text(value: &Value, visit: &mut impl FnMut(&str)) {
    match value {
        Value::String(text) => visit(text),
        Value::Array(values) => values.iter().for_each(|value| for_each_text(value, visit)),
        Value::Object(fields) => fields
            .values()
            .for_each(|value| for_each_text(value, visit)),
        _ => {}
    }
}

fn unreadable(error: impl std::fmt::Display) -> String {
    eprintln!("[QMO] Could not tell which backups are needed: {error}");
    UNREADABLE.into()
}

/// The backups that some history mentions.
#[derive(Default)]
pub struct Citations {
    stamps: HashSet<String>,
    /// Damaged files. What can be read of them still counts.
    damaged: Vec<String>,
    /// Checkpoints that were damaged. The newest backups of a job are not in
    /// its checkpoint, so for these the names of its files count too.
    damaged_jobs: Vec<String>,
    visited: HashSet<PathBuf>,
}

impl Citations {
    /// Fails if any history could not be read: then nothing can be deleted.
    pub fn read(state: &AppState) -> Result<Self, String> {
        // What was not saved yet would be missing.
        state.storage.flush()?;
        let mut citations = Self::default();
        citations.add(&serde_json::to_vec(&state.undo_stack).map_err(unreadable)?);
        for folder in JOB_FOLDERS {
            citations.add_folder(&state.storage.data_dir().join(folder))?;
        }
        citations.damaged_jobs = std::mem::take(&mut citations.damaged);
        citations.add_folder(&state.storage.workspaces_dir())?;
        Ok(citations)
    }

    /// Every file counts, damaged ones included, except the archived copy of a
    /// history that the workspace took over: what is no longer in its own
    /// cannot be undone, and that copy would keep its backups forever.
    fn add_folder(&mut self, folder: &Path) -> Result<(), String> {
        for entry in walkdir::WalkDir::new(folder) {
            match entry {
                Ok(entry) if entry.file_type().is_file() && !is_taken_over(entry.path()) => {
                    if let Some(bytes) = json::read_bytes(entry.path())? {
                        self.add(&bytes);
                    }
                }
                Ok(_) => {}
                Err(error) if is_missing(&error) => {}
                Err(error) => return Err(unreadable(error)),
            }
        }
        Ok(())
    }

    /// The histories that older versions left in the albums that contain
    /// `folder`, which this one may not have imported yet.
    pub fn add_albums_around(&mut self, folder: &Path) -> Result<(), String> {
        for album in folder.ancestors() {
            if !self.visited.insert(album.to_path_buf()) {
                break;
            }
            for name in [APP_FOLDER_NAME, LEGACY_APP_FOLDER_NAME] {
                let session = album.join(name).join("session.json");
                if let Some(bytes) = json::read_bytes(&session)? {
                    self.add(&bytes);
                }
            }
        }
        Ok(())
    }

    fn add(&mut self, bytes: &[u8]) {
        let Ok(value) = serde_json::from_slice::<Value>(bytes) else {
            self.damaged
                .push(String::from_utf8_lossy(bytes).into_owned());
            return;
        };
        for_each_text(&value, &mut |text| {
            let name = text.rsplit(['/', '\\']).next().unwrap_or(text);
            if let Some(stamp) = stamp(name) {
                self.stamps.insert(stamp.to_string());
            }
        });
    }

    /// A file that the app did not name counts as needed.
    pub fn need(&self, backup: &Path) -> bool {
        stamp(&name_of(backup)).is_none_or(|stamp| {
            let mut damaged = self.damaged.iter().chain(&self.damaged_jobs);
            self.stamps.contains(stamp) || damaged.any(|text| text.contains(stamp))
        }) || self.is_of_a_damaged_job(&name_of(backup))
    }

    fn is_of_a_damaged_job(&self, backup: &str) -> bool {
        let original = stamp(backup)
            .and_then(|stamp| backup.split(stamp).next())
            .map(|stem| stem.trim_end_matches('_'));
        original.is_some_and(|stem| {
            let ways = [format!("/{stem}"), format!("\\{stem}")];
            let mut texts = self.damaged_jobs.iter();
            texts.any(|text| ways.iter().any(|way| text.contains(way)))
        })
    }
}

fn is_taken_over(file: &Path) -> bool {
    let folder = file.parent().filter(|folder| name_of(folder) == "imported");
    let session = folder
        .and_then(Path::parent)
        .map(|id| id.join("session.json"));
    let name = name_of(file);
    name.ends_with(".json")
        && !name.ends_with(".unused.json")
        && session.is_some_and(|session| {
            let bytes = std::fs::read(session).unwrap_or_default();
            serde_json::from_slice::<serde::de::IgnoredAny>(&bytes).is_ok()
        })
}

fn is_missing(error: &walkdir::Error) -> bool {
    error
        .io_error()
        .is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound)
}

/// The files of the jobs that can still go on.
///
/// A checkpoint is on disk from before its job is queued until the history has
/// its replacements, so with the state locked none can be missing here.
pub struct LiveJobs {
    paths: Vec<String>,
    /// Albums with jobs that know them by another path, such as the one they
    /// had with another drive letter. Any of their files can be of the job.
    moved_albums: Vec<String>,
}

impl LiveJobs {
    /// Fails if a checkpoint could not be read: any file can be of its job.
    pub fn read(storage: &Storage) -> Result<Self, String> {
        let mut paths = Vec::new();
        let mut moved_albums = Vec::new();
        let albums = storage.workspaces()?;
        for folder in JOB_FOLDERS {
            let folder = storage.data_dir().join(folder);
            let entries = match std::fs::read_dir(&folder) {
                Ok(entries) => entries,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(unreadable(error)),
            };
            for entry in entries {
                let path = entry.map_err(unreadable)?.path();
                if path.extension().is_none_or(|extension| extension != "json") {
                    continue;
                }
                let Some(bytes) = json::read_bytes(&path)? else {
                    continue;
                };
                let job: Value = serde_json::from_slice(&bytes).map_err(unreadable)?;
                for_each_text(&job, &mut |text| {
                    if Path::new(text).is_absolute() {
                        paths.push(text.to_string());
                    }
                });
                let field = |name: &str| job["job"][name].as_str();
                let album = albums
                    .iter()
                    .find(|album| Some(album.id.as_str()) == field("workspace_id"));
                if let Some(album) = album {
                    let root = field("workspace_root");
                    if !root.is_some_and(|root| same_path(root, &album.path)) {
                        moved_albums.push(album.path.clone());
                    }
                }
            }
        }
        Ok(Self {
            paths,
            moved_albums,
        })
    }

    /// Whether some job has files in `folder` or below. Its temporaries and
    /// its newest backups are there too, and no checkpoint names them all.
    pub fn work_in(&self, folder: &Path) -> bool {
        let inside = folder.to_string_lossy();
        let mut paths = self.paths.iter().chain(&self.moved_albums);
        paths.any(|path| is_inside(folder, path))
            || self
                .moved_albums
                .iter()
                .any(|album| is_inside(Path::new(album), &inside))
    }
}
