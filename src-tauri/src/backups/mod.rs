//! The originals that the app sets aside inside the album when something takes
//! their place, and what an interrupted operation leaves behind.
//!
//! ```text
//! <folder>/.quick-media-organizer/backups/   hidden on Windows, gone when empty
//! ```
//!
//! They are in the album because that way setting a file aside is a rename. A
//! backup is deleted only when the user asks and only if no history needs it.

mod claims;
pub mod overview;
pub mod recovery;
#[cfg(test)]
mod tests;

use crate::path_util::APP_FOLDER_NAME;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const FOLDER: &str = "backups";
/// Up to 0.2.0, trims and batch conversions had one each.
const OLD_FOLDERS: [&str; 2] = ["trim-backups", "batch-backups"];

/// Where the backups of the files in `folder` go.
pub fn folder_in(folder: &Path) -> PathBuf {
    folder.join(APP_FOLDER_NAME).join(FOLDER)
}

/// Where the backup of `source` goes when something replaces it. `album` is the
/// open folder, which receives the ones of its videos if they are cut. The
/// only place that decides it.
pub fn folder_for(source: &Path, album: Option<&Path>) -> PathBuf {
    let beside = || source.parent().unwrap_or_else(|| Path::new("."));
    folder_in(
        album
            .filter(|album| source.starts_with(album))
            .unwrap_or_else(beside),
    )
}

/// Every folder where a backup from `folder` can be: older versions had
/// others, and the ones that some job needs are not moved.
pub fn all_beside(folder: &Path) -> Vec<PathBuf> {
    backup_folders(&folder.join(APP_FOLDER_NAME)).collect()
}

/// The path that a backup at `path` gets when the folders of older versions
/// are joined. Any other path stays the same.
pub fn current_path(path: &Path) -> PathBuf {
    let joined = || {
        let folder = path.parent().filter(|folder| is_backup_folder(folder))?;
        Some(app_folder_of(folder)?.join(FOLDER).join(path.file_name()?))
    };
    joined().unwrap_or_else(|| path.to_path_buf())
}

/// Points `path` to where its backup is now, if it changed folder: this album,
/// or a job, may have been away when it did. Returns whether it changed.
pub fn follow(path: &mut String) -> bool {
    let old = Path::new(path.as_str());
    let current = current_path(old);
    if current == old || old.exists() || !current.is_file() {
        return false;
    }
    *path = current.to_string_lossy().into_owned();
    true
}

/// Creates a folder of [`folder_in`].
pub fn create(folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    if let Some(app_folder) = app_folder_of(folder) {
        hide(app_folder);
    }
    Ok(())
}

/// Deletes the folder where `backup` was, and the one of the app, as long as
/// nothing is left in them.
pub fn tidy_after(backup: &Path) {
    let folder = backup.parent().filter(|folder| is_backup_folder(folder));
    if let Some(app_folder) = folder.and_then(app_folder_of) {
        remove_if_empty(app_folder);
    }
}

fn remove_if_empty(app_folder: &Path) {
    // `remove_dir` refuses when there is something inside.
    for folder in backup_folders(app_folder) {
        let _ = fs::remove_dir(folder);
    }
    let _ = fs::remove_dir(app_folder);
}

fn backup_folders(app_folder: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    std::iter::once(FOLDER)
        .chain(OLD_FOLDERS)
        .map(|name| app_folder.join(name))
}

fn is_backup_folder(folder: &Path) -> bool {
    app_folder_of(folder).is_some_and(|app| backup_folders(app).any(|known| known == folder))
}

fn app_folder_of(folder: &Path) -> Option<&Path> {
    folder.parent().filter(|parent| {
        parent
            .file_name()
            .is_some_and(|name| name == APP_FOLDER_NAME)
    })
}

/// Best effort: some disks have no such attribute.
#[cfg(windows)]
fn hide(folder: &Path) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileAttributesW, SetFileAttributesW, FILE_ATTRIBUTE_HIDDEN, INVALID_FILE_ATTRIBUTES,
    };

    let path: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: `path` ends in zero and outlives both calls.
    unsafe {
        let attributes = GetFileAttributesW(path.as_ptr());
        if attributes != INVALID_FILE_ATTRIBUTES && attributes & FILE_ATTRIBUTE_HIDDEN == 0 {
            SetFileAttributesW(path.as_ptr(), attributes | FILE_ATTRIBUTE_HIDDEN);
        }
    }
}

/// The dot is enough.
#[cfg(not(windows))]
fn hide(_folder: &Path) {}

/// The date and time in the name of a backup, `clip_20260829_101500_123.mp4`.
/// It is unique, and unlike the rest of the name no disk or file spells it in
/// another way. `None` if the app did not name that file.
fn stamp(name: &str) -> Option<&str> {
    let is_number = |text: &str, length: usize| {
        text.len() == length && text.bytes().all(|byte| byte.is_ascii_digit())
    };
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let mut parts = stem.rsplit('_');
    let (last, middle, first) = (parts.next()?, parts.next()?, parts.next()?);
    let length = if is_number(last, 6) && is_number(middle, 8) {
        middle.len() + 1 + last.len()
    } else if is_number(last, last.len().max(1)) && is_number(middle, 6) && is_number(first, 8) {
        // What comes before is the name of the video.
        parts.next()?;
        first.len() + middle.len() + last.len() + 2
    } else {
        return None;
    };
    stem.get(stem.len() - length..)
}

/// The files directly in `folder`. One that cannot be read has none.
fn files_in(folder: &Path) -> Vec<PathBuf> {
    fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.path())
        .collect()
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
