//! Free names, and how to tell one version of a file from another.

use crate::fs_util::rename_new;
use crate::path_util::shorten_stem;
use filetime::FileTime;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Enough to notice that a file is no longer the one it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fingerprint {
    pub size: u64,
    /// Since 1970.
    pub modified_ns: i64,
}

impl Fingerprint {
    pub fn of(path: &Path) -> io::Result<Self> {
        let metadata = fs::metadata(path)?;
        let modified = FileTime::from_last_modification_time(&metadata);
        Ok(Self {
            size: metadata.len(),
            modified_ns: modified
                .unix_seconds()
                .saturating_mul(1_000_000_000)
                .saturating_add(i64::from(modified.nanoseconds())),
        })
    }

    pub fn matches(&self, path: &Path) -> bool {
        Self::of(path).is_ok_and(|current| current == *self)
    }

    /// [`matches`](Self::matches) for a file that may have been in another
    /// disk: FAT keeps the dates in steps of two seconds.
    pub fn matches_moved(&self, path: &Path) -> bool {
        const STEP_NS: u64 = 2_000_000_000;
        Self::of(path).is_ok_and(|current| {
            current.size == self.size && current.modified_ns.abs_diff(self.modified_ns) <= STEP_NS
        })
    }
}

/// A finished file that is about to get its name. Written down first, it tells
/// after a crash whether it did.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Publication {
    pub temporary: PathBuf,
    /// If it was taken, the file gets one of [`names_beside`].
    pub wanted: PathBuf,
    pub file: Fingerprint,
}

impl Publication {
    /// Where the file is, if it has its name.
    pub fn find(&self) -> Option<PathBuf> {
        // Elsewhere a rename can be a link and a removal, and stop in between.
        if cfg!(windows) && self.temporary.exists() {
            return None;
        }
        if self.file.matches(&self.wanted) {
            return Some(self.wanted.clone());
        }
        let present: HashSet<OsString> = fs::read_dir(self.wanted.parent()?)
            .ok()?
            .filter_map(Result::ok)
            .map(|entry| entry.file_name())
            .collect();
        names_beside(&self.wanted)
            .filter(|path| path.file_name().is_some_and(|name| present.contains(name)))
            .find(|path| self.file.matches(path))
    }
}

/// `match.mp4`, `match (2).mp4`... The first ones may be taken.
pub fn numbered_names(folder: &Path, stem: &str, extension: &str) -> impl Iterator<Item = PathBuf> {
    let (folder, stem) = (folder.to_path_buf(), stem.to_string());
    let extension = match extension {
        "" => String::new(),
        extension => format!(".{extension}"),
    };
    (1..10_000).map(move |attempt| match attempt {
        1 => folder.join(format!("{stem}{extension}")),
        _ => folder.join(format!("{stem} ({attempt}){extension}")),
    })
}

/// Moves `from` to the first of `names` that nobody has.
pub fn move_to_free_name(from: &Path, names: impl Iterator<Item = PathBuf>) -> io::Result<PathBuf> {
    for name in names {
        match rename_new(from, &name) {
            Ok(()) => return Ok(name),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        format!("There is no free name for {}.", from.display()),
    ))
}

/// `match (2).mp4`, `match (3).mp4`... for when `path` is taken.
pub fn names_beside(path: &Path) -> impl Iterator<Item = PathBuf> {
    /// Room for ` (9999)` and the dot.
    const ENDING: usize = 8;
    let text =
        |part: Option<&std::ffi::OsStr>| part.unwrap_or_default().to_string_lossy().into_owned();
    let folder = path.parent().unwrap_or(Path::new("."));
    let (stem, extension) = (text(path.file_stem()), text(path.extension()));
    let stem = shorten_stem(&stem, extension.len() + ENDING);
    numbered_names(folder, stem, &extension).skip(1)
}

/// Gets whatever is at `path` out of the way without losing it.
pub fn set_aside(path: &Path) -> io::Result<PathBuf> {
    move_to_free_name(path, names_beside(path))
}

/// Fails when another program keeps the file from being renamed.
#[cfg(windows)]
pub fn check_can_be_renamed(path: &Path) -> io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::DELETE;

    fs::OpenOptions::new()
        .access_mode(DELETE)
        .open(path)
        .map(|_| ())
}

/// Elsewhere an open file can always be renamed.
#[cfg(not(windows))]
pub fn check_can_be_renamed(_path: &Path) -> io::Result<()> {
    Ok(())
}

/// Another program has it, or the system does not allow it.
pub fn is_in_use(error: &io::Error) -> bool {
    /// `ERROR_SHARING_VIOLATION` and `ERROR_LOCK_VIOLATION`.
    const BUSY: [i32; 2] = [32, 33];
    error.kind() == io::ErrorKind::PermissionDenied
        || (cfg!(windows)
            && error
                .raw_os_error()
                .is_some_and(|code| BUSY.contains(&code)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_taken_name_is_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let (new, taken) = (dir.path().join("new"), dir.path().join("match_cut.mp4"));
        fs::write(&new, b"new").unwrap();
        fs::write(&taken, b"mine").unwrap();
        // A folder takes a name too.
        fs::create_dir(dir.path().join("match_cut (2).mp4")).unwrap();

        let error = rename_new(&new, &taken).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        let names = numbered_names(dir.path(), "match_cut", "mp4");
        let free = move_to_free_name(&new, names).unwrap();

        assert_eq!(free, dir.path().join("match_cut (3).mp4"));
        assert_eq!(fs::read(free).unwrap(), b"new");
        assert_eq!(fs::read(taken).unwrap(), b"mine");
        assert!(!new.exists());
    }

    #[test]
    fn long_paths_can_be_renamed() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("a".repeat(120)).join("b".repeat(120));
        fs::create_dir_all(&folder).unwrap();
        let video = folder.join("match.mp4");
        fs::write(&video, b"video").unwrap();
        let aside = set_aside(&video).unwrap();
        assert_eq!(aside, folder.join("match (2).mp4"));
        assert_eq!(fs::read(aside).unwrap(), b"video");
    }
}
