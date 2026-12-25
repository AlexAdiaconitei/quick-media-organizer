//! Reading and writing the app's JSON files without ever losing one.
//!
//! - Writes go to a temporary file that is flushed and renamed into place.
//! - A file that is not valid is moved aside as `<name>.corrupt`, never
//!   overwritten.
//! - A file from a newer version of the app is neither used nor overwritten.
//! - A file that exists but cannot be read (locked, no permission) is an
//!   error. Taking it for a missing one would replace it with defaults.

use super::{NEWER_VERSION, UNREADABLE};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// Shared by `settings.json`, `workspaces.json` and every `session.json`.
pub const SCHEMA_VERSION: u32 = 1;

const ERROR_SHARING_VIOLATION: i32 = 32;
/// With the computer busy, a scan of milliseconds can take a good part of a
/// second. Losing a save is worse than waiting for it.
const HELD_AT_MOST: Duration = Duration::from_secs(2);

#[derive(Debug)]
pub enum Parsed<T> {
    Ready(T),
    /// Written by a newer version of the app.
    Newer,
    Corrupt,
}

#[derive(Deserialize)]
struct Header {
    /// Files from before 0.3.0 carry no version.
    #[serde(default)]
    schema_version: u32,
}

pub fn parse<T: DeserializeOwned>(bytes: &[u8]) -> Parsed<T> {
    match serde_json::from_slice::<Header>(bytes) {
        // Checked first: a newer file may not fit the current types, and that
        // does not make it corrupt.
        Ok(header) if header.schema_version > SCHEMA_VERSION => Parsed::Newer,
        Ok(_) => serde_json::from_slice(bytes).map_or(Parsed::Corrupt, Parsed::Ready),
        Err(_) => Parsed::Corrupt,
    }
}

/// `None` when there is no such file.
pub fn read_bytes(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => {
            eprintln!("[QMO] Could not read {}: {error}", path.display());
            Err(UNREADABLE.into())
        }
    }
}

/// Moves an invalid file out of the way, next to where it was.
pub fn set_aside(path: &Path) -> Result<PathBuf, String> {
    let kept = free_name(path, "corrupt");
    fs::rename(path, &kept).map_err(|error| {
        eprintln!("[QMO] Could not set {} aside: {error}", path.display());
        UNREADABLE.to_string()
    })?;
    Ok(kept)
}

/// `session.json.corrupt`, then `session.json.corrupt-2`...
fn free_name(path: &Path, suffix: &str) -> PathBuf {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default();
    let first = path.with_file_name(format!("{name}.{suffix}"));
    std::iter::once(first)
        .chain((2..).map(|number| path.with_file_name(format!("{name}.{suffix}-{number}"))))
        .find(|candidate| !candidate.exists())
        .unwrap_or_else(|| path.with_extension(suffix))
}

/// Saves one of the versioned files, unless what is there now came from a
/// newer version of the app.
pub fn write_versioned<T: Serialize>(path: &Path, value: &T) -> Result<Vec<u8>, String> {
    if let Some(current) = read_bytes(path)? {
        match parse::<serde::de::IgnoredAny>(&current) {
            Parsed::Ready(_) => {}
            Parsed::Newer => return Err(NEWER_VERSION.into()),
            Parsed::Corrupt => {
                set_aside(path)?;
            }
        }
    }
    let content = serde_json::to_vec_pretty(value).map_err(|error| error.to_string())?;
    write_atomically(path, &content)?;
    Ok(content)
}

/// A plain `fs::write` truncates first, so losing power or being killed
/// halfway would leave a file that no longer parses.
pub fn write_atomically(path: &Path, content: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let temporary = temporary_name(path);
    #[cfg(test)]
    let content = &faults::apply(path, content)?;
    let written = File::create_new(&temporary)
        .and_then(|mut file| {
            file.write_all(content)?;
            // Otherwise the rename can reach the disk before the contents.
            file.sync_all()
        })
        .and_then(|()| replace(&temporary, path));
    #[cfg(test)]
    crate::fs_util::steps::taken(path);
    written.map_err(|error| {
        let _ = fs::remove_file(&temporary);
        error.to_string()
    })
}

/// Never the same twice, so that two writes cannot mix.
fn temporary_name(path: &Path) -> PathBuf {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let number = COUNTER.fetch_add(1, Ordering::Relaxed);
    path.with_extension(format!("{}-{number}.tmp", std::process::id()))
}

/// Antivirus and backup tools hold files open for a moment on Windows. It
/// answers "access denied" if that is the destination, and "in use" if it is
/// the file being renamed.
fn replace(from: &Path, to: &Path) -> std::io::Result<()> {
    let held = |error: &std::io::Error| {
        error.kind() == ErrorKind::PermissionDenied
            || (cfg!(windows) && error.raw_os_error() == Some(ERROR_SHARING_VIOLATION))
    };
    let give_up = Instant::now() + HELD_AT_MOST;
    loop {
        match fs::rename(from, to) {
            Err(error) if held(&error) && Instant::now() < give_up => {
                std::thread::sleep(Duration::from_millis(25));
            }
            result => return result,
        }
    }
}

/// Disks that fail, for tests: one write at a chosen path, on any system.
#[cfg(test)]
pub mod faults {
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    #[derive(Clone, Copy, PartialEq)]
    pub enum Fault {
        /// Nothing can be written.
        Fails,
        /// Says it was written, but part of it is missing.
        Truncates,
    }

    static ACTIVE: Mutex<Vec<(PathBuf, Fault)>> = Mutex::new(Vec::new());

    /// Lasts until it is dropped.
    pub struct Guard(PathBuf);

    pub fn inject(path: &Path, fault: Fault) -> Guard {
        ACTIVE.lock().unwrap().push((path.to_path_buf(), fault));
        Guard(path.to_path_buf())
    }

    impl Drop for Guard {
        fn drop(&mut self) {
            ACTIVE.lock().unwrap().retain(|(path, _)| *path != self.0);
        }
    }

    pub(super) fn apply(path: &Path, content: &[u8]) -> Result<Vec<u8>, String> {
        let active = ACTIVE.lock().unwrap();
        match active.iter().find(|(faulty, _)| faulty == path) {
            Some((_, Fault::Fails)) => Err("the disk is full".into()),
            Some((_, Fault::Truncates)) => Ok(content[..content.len() / 2].to_vec()),
            None => Ok(content.to_vec()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::faults::{inject, Fault};
    use super::*;
    use serde_json::{json, Value};

    #[test]
    fn a_file_from_a_newer_version_is_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.json");
        let newer = br#"{"schema_version": 99, "undo_stack": {"another": "shape"}}"#;
        fs::write(&path, newer).unwrap();

        assert_eq!(
            write_versioned(&path, &json!({})).unwrap_err(),
            NEWER_VERSION
        );
        assert_eq!(fs::read(&path).unwrap(), newer);
        assert!(matches!(parse::<Vec<u8>>(newer), Parsed::Newer));
    }

    #[test]
    fn every_corrupt_copy_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.json");
        for content in ["{ first", "{ second"] {
            fs::write(&path, content).unwrap();
            write_versioned(&path, &json!({ "schema_version": 1 })).unwrap();
        }

        let read = |name: &str| fs::read_to_string(dir.path().join(name)).unwrap();
        assert_eq!(read("session.json.corrupt"), "{ first");
        assert_eq!(read("session.json.corrupt-2"), "{ second");
        assert!(serde_json::from_str::<Value>(&read("session.json")).is_ok());
    }

    #[test]
    fn a_failed_write_keeps_the_previous_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        write_versioned(&path, &json!({ "schema_version": 1 })).unwrap();
        let before = fs::read(&path).unwrap();

        let _fault = inject(&path, Fault::Fails);
        assert!(write_versioned(&path, &json!({ "schema_version": 1, "x": 1 })).is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    #[test]
    fn two_writes_at_once_do_not_mix() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.json");
        std::thread::scope(|scope| {
            for letter in ["a", "b", "c"] {
                let path = &path;
                scope.spawn(move || {
                    for _ in 0..10 {
                        write_atomically(path, letter.repeat(50_000).as_bytes()).unwrap();
                    }
                });
            }
        });
        let content = fs::read_to_string(&path).unwrap();
        assert_eq!(content, content[..1].repeat(50_000));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    /// r10 of the review: this one is error 32, not "access denied".
    #[cfg(windows)]
    #[test]
    fn a_file_being_scanned_is_waited_for() {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;

        let dir = tempfile::tempdir().unwrap();
        for held in ["from", "to"] {
            let (from, to) = (dir.path().join("from"), dir.path().join("to"));
            fs::write(&from, "new").unwrap();
            fs::write(&to, "old").unwrap();
            let scanner = fs::OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ)
                .open(dir.path().join(held))
                .unwrap();
            let scan = std::thread::spawn(move || {
                // What it can take with the computer busy.
                std::thread::sleep(Duration::from_millis(500));
                drop(scanner);
            });
            replace(&from, &to).unwrap();
            assert_eq!(fs::read_to_string(&to).unwrap(), "new");
            scan.join().unwrap();
        }
    }
}
