//! What the app stores, where and how much, and freeing what can be freed.

use super::claims::{Citations, LiveJobs};
use super::recovery::original_name;
use super::{backup_folders, files_in, is_backup_folder, name_of, stamp, tidy_after};
use crate::cut::TrimNote;
use crate::fs_util::remove_file;
use crate::media::find_own_files;
use crate::state::AppState;
use crate::workspaces::{self, Availability};
use serde::Serialize;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// What the app keeps in its cache folder. On Windows the profile of the
/// webview is there too, and that is not ours to delete.
const CACHE_ENTRIES: [&str; 6] = [
    "previews",
    "thumbnails",
    "details",
    "filmstrips",
    "batch-estimates",
    "capabilities.json",
];
/// In the data folder only when `QMO_DATA_DIR` puts everything together.
const NOT_DATA: [&str; 2] = ["cache", "webview"];

#[derive(Debug, Serialize)]
pub struct Overview {
    pub data: Place,
    pub cache: Place,
    /// Only those where the app has something.
    pub albums: Vec<AlbumFiles>,
    /// Names of the ones whose disk is not there.
    pub unavailable: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Place {
    pub path: String,
    pub bytes: u64,
}

#[derive(Debug, Serialize)]
pub struct AlbumFiles {
    pub name: String,
    pub path: String,
    /// A folder with backups, to have a look at them.
    pub folder: Option<String>,
    /// Backups that some undo needs, or whose job or trim has not finished.
    pub needed_count: usize,
    pub needed_bytes: u64,
    pub orphans: Vec<StoredFile>,
    /// Originals that an interrupted operation may have left without a name.
    pub interrupted: Vec<StoredFile>,
}

#[derive(Debug, Serialize)]
pub struct StoredFile {
    pub path: String,
    pub name: String,
    pub bytes: u64,
}

#[derive(Debug, Serialize)]
pub struct Freed {
    pub count: usize,
    pub bytes: u64,
    /// Could not be deleted, or turned out to be needed.
    pub kept: usize,
}

/// Decides about each backup.
struct Judge {
    citations: Citations,
    jobs: LiveJobs,
}

impl Judge {
    fn new(state: &AppState) -> Result<Self, String> {
        Ok(Self {
            citations: Citations::read(state)?,
            jobs: LiveJobs::read(&state.storage)?,
        })
    }

    /// Whether nothing in the app has a use for `backup`, which is directly in
    /// a backup folder.
    fn is_orphan(&mut self, backup: &Path) -> Result<bool, String> {
        let Some(album) = backup.ancestors().nth(3) else {
            return Ok(false);
        };
        self.citations.add_albums_around(album)?;
        Ok(!self.citations.need(backup)
            && !TrimNote::path_for(backup).exists()
            && !self.jobs.work_in(album))
    }
}

/// Goes through every known album, so the state is only locked at the
/// beginning.
pub fn read(state: &Mutex<AppState>, cache_dir: &Path) -> Result<Overview, String> {
    let (storage, open_album, mut judge) = {
        let guard = state.lock().map_err(|error| error.to_string())?;
        (
            Arc::clone(&guard.storage),
            guard.folder_path.clone(),
            Judge::new(&guard)?,
        )
    };
    let mut unavailable = Vec::new();
    let mut folders: Vec<PathBuf> = open_album.into_iter().collect();
    for workspace in workspaces::list(&storage)? {
        let path = PathBuf::from(&workspace.path);
        if folders.contains(&path) {
            continue;
        }
        if workspace.availability == Availability::Available {
            folders.push(path);
        } else {
            unavailable.push(workspace.name);
        }
    }

    let mut albums = Vec::new();
    // An album can be inside another one.
    let mut seen = HashSet::new();
    for folder in folders {
        match read_album(&folder, &mut judge, &mut seen) {
            Ok(album) => albums.extend(album),
            Err(error) => {
                eprintln!("[QMO] {}: {error}", folder.display());
                unavailable.push(name_of(&folder));
            }
        }
    }
    let data_dir = storage.data_dir();
    Ok(Overview {
        data: Place {
            path: data_dir.to_string_lossy().into_owned(),
            bytes: size_of_data(data_dir),
        },
        cache: Place {
            path: cache_dir.to_string_lossy().into_owned(),
            bytes: cache_entries(cache_dir).map(|entry| size_of(&entry)).sum(),
        },
        albums,
        unavailable,
    })
}

fn read_album(
    folder: &Path,
    judge: &mut Judge,
    seen: &mut HashSet<PathBuf>,
) -> Result<Option<AlbumFiles>, String> {
    let own = find_own_files(folder)?;
    let mut album = AlbumFiles {
        name: folder
            .file_name()
            .unwrap_or(folder.as_os_str())
            .to_string_lossy()
            .into_owned(),
        path: folder.to_string_lossy().into_owned(),
        folder: None,
        needed_count: 0,
        needed_bytes: 0,
        orphans: Vec::new(),
        interrupted: Vec::new(),
    };
    let app_folders = own
        .folders
        .iter()
        .filter(|path| seen.insert(path.to_path_buf()));
    for backups in app_folders.flat_map(|path| backup_folders(path)) {
        for path in files_in(&backups) {
            if stamp(&name_of(&path)).is_none() || TrimNote::is_note(&path) {
                continue;
            }
            album
                .folder
                .get_or_insert_with(|| backups.to_string_lossy().into_owned());
            let file = describe(&path, name_of(&path));
            if judge.is_orphan(&path)? {
                album.orphans.push(file);
            } else {
                album.needed_count += 1;
                album.needed_bytes += file.bytes;
            }
        }
    }
    for path in own.unfinished {
        let is_free = path
            .parent()
            .is_some_and(|folder| !judge.jobs.work_in(folder));
        if let Some(name) = original_name(&path).filter(|_| is_free) {
            if seen.insert(path.clone()) {
                album.interrupted.push(describe(&path, name));
            }
        }
    }
    let is_empty =
        album.needed_count == 0 && album.orphans.is_empty() && album.interrupted.is_empty();
    Ok((!is_empty).then_some(album))
}

fn describe(path: &Path, name: String) -> StoredFile {
    StoredFile {
        path: path.to_string_lossy().into_owned(),
        name,
        bytes: size_of(path),
    }
}

/// Deletes those of `paths` that are backups nobody needs, as of now: the
/// history may have changed since the user saw the list.
pub fn delete_orphans(state: &mut AppState, paths: &[PathBuf]) -> Result<Freed, String> {
    let mut judge = Judge::new(state)?;
    let mut freed = Freed {
        count: 0,
        bytes: 0,
        kept: 0,
    };
    for path in paths {
        let is_backup = path.parent().is_some_and(is_backup_folder)
            && path
                .symlink_metadata()
                .is_ok_and(|metadata| metadata.is_file());
        let bytes = size_of(path);
        if is_backup && judge.is_orphan(path)? && remove_file(path).is_ok() {
            freed.count += 1;
            freed.bytes += bytes;
            tidy_after(path);
        } else {
            freed.kept += 1;
        }
    }
    Ok(freed)
}

/// Whatever is in use stays. Returns the bytes that are free now.
pub fn clear_cache(cache_dir: &Path) -> u64 {
    let entries: Vec<PathBuf> = cache_entries(cache_dir).collect();
    let before: u64 = entries.iter().map(|entry| size_of(entry)).sum();
    for entry in &entries {
        delete_tree(entry);
    }
    let after: u64 = entries.iter().map(|entry| size_of(entry)).sum();
    before.saturating_sub(after)
}

/// `remove_dir_all` stops at the first file that another program has open.
fn delete_tree(root: &Path) {
    let entries = walkdir::WalkDir::new(root).contents_first(true);
    for entry in entries.into_iter().filter_map(Result::ok) {
        let _ = if entry.file_type().is_dir() {
            fs::remove_dir(entry.path())
        } else {
            fs::remove_file(entry.path())
        };
    }
}

fn cache_entries(cache_dir: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    CACHE_ENTRIES.iter().map(|name| cache_dir.join(name))
}

fn size_of_data(data_dir: &Path) -> u64 {
    fs::read_dir(data_dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|entry| !NOT_DATA.iter().any(|name| entry.file_name() == *name))
        .map(|entry| size_of(&entry.path()))
        .sum()
}

/// Of a file or of everything in a folder.
fn size_of(path: &Path) -> u64 {
    walkdir::WalkDir::new(path)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file())
        .filter_map(|entry| entry.metadata().ok())
        .map(|metadata| metadata.len())
        .sum()
}
