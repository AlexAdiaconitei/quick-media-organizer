//! Who still needs a file: a saved history or a job that has not finished.
//!
//! Both are read as plain JSON, whatever their version and the folder they
//! name. Taking for needed a file that is not only costs its space.

use super::{name_of, stamp};
use crate::path_util::{APP_FOLDER_NAME, LEGACY_APP_FOLDER_NAME};
use crate::state::AppState;
use crate::storage::{is_inside, json, Storage, UNREADABLE};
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
    visited: HashSet<PathBuf>,
}

impl Citations {
    /// Fails if any history could not be read: then nothing can be deleted.
    pub fn read(state: &AppState) -> Result<Self, String> {
        // What was not saved yet would be missing.
        state.storage.flush()?;
        let mut citations = Self::default();
        citations.add(&serde_json::to_vec(&state.undo_stack).map_err(unreadable)?);
        citations.add_folder(&state.storage.workspaces_dir())?;
        for folder in JOB_FOLDERS {
            citations.add_folder(&state.storage.data_dir().join(folder))?;
        }
        Ok(citations)
    }

    /// Every file counts, archived and damaged ones included.
    fn add_folder(&mut self, folder: &Path) -> Result<(), String> {
        for entry in walkdir::WalkDir::new(folder) {
            match entry {
                Ok(entry) if entry.file_type().is_file() => {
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
            self.stamps.contains(stamp) || self.damaged.iter().any(|text| text.contains(stamp))
        })
    }
}

fn is_missing(error: &walkdir::Error) -> bool {
    error
        .io_error()
        .is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound)
}

/// The files of the jobs that can still go on.
pub struct LiveJobs(Vec<String>);

impl LiveJobs {
    /// Fails if a checkpoint could not be read: any file can be of its job.
    pub fn read(storage: &Storage) -> Result<Self, String> {
        let mut paths = Vec::new();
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
            }
        }
        Ok(Self(paths))
    }

    /// Whether some job has files in `folder` or below. Its temporaries and
    /// its newest backups are there too, and no checkpoint names them all.
    pub fn work_in(&self, folder: &Path) -> bool {
        self.0.iter().any(|path| is_inside(folder, path))
    }
}
