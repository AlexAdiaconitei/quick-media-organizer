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
use std::time::Duration;

/// Shared by `settings.json`, `workspaces.json` and every `session.json`.
pub const SCHEMA_VERSION: u32 = 1;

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
    let temporary = path.with_extension("tmp");
    let written = File::create(&temporary)
        .and_then(|mut file| {
            file.write_all(content)?;
            // Otherwise the rename can reach the disk before the contents.
            file.sync_all()
        })
        .and_then(|()| replace(&temporary, path));
    written.map_err(|error| {
        let _ = fs::remove_file(&temporary);
        error.to_string()
    })
}

/// Antivirus and backup tools hold files open for a moment on Windows.
fn replace(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut attempts = 0;
    loop {
        match fs::rename(from, to) {
            Err(error) if error.kind() == ErrorKind::PermissionDenied && attempts < 4 => {
                attempts += 1;
                std::thread::sleep(Duration::from_millis(25));
            }
            result => return result,
        }
    }
}

#[cfg(test)]
mod tests {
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

        // A folder in the temporary file's place makes the write fail.
        fs::create_dir(path.with_extension("tmp")).unwrap();
        assert!(write_versioned(&path, &json!({ "schema_version": 1, "x": 1 })).is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
    }
}
