//! Tells whether two paths lead to the same folder.

use super::paths::path_key;
use super::UNAVAILABLE;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Component, Path, PathBuf};

/// A folder that existed and could be listed a moment ago.
#[derive(Debug, Clone)]
pub struct Folder {
    pub path: PathBuf,
    pub identity: Identity,
}

/// What was known about a folder the last time it was reached. It lets the
/// registry recognise it without touching any other disk.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    /// Real path: the case on disk, links followed, and the network share
    /// behind a mapped letter.
    #[serde(default)]
    pub canonical: Option<String>,
    /// Serial number of a local volume (Windows). Two memory cards take the
    /// same letter and hold the same `DCIM\100CANON\IMG_0001.JPG`.
    #[serde(default)]
    pub volume: Option<u64>,
    /// Number of the folder inside its volume (Windows). Hints that a network
    /// path and a local one are the same place.
    #[serde(default)]
    pub file_id: Option<String>,
}

impl Folder {
    /// Reaches the disk, which can take a long time on a network share: never
    /// call it with the app state locked, except to reopen what is open.
    pub fn probe(path: &Path) -> Result<Self, String> {
        let path = tidy(path);
        // Listing it is what tells an empty folder from one out of reach.
        if let Err(error) = fs::read_dir(&path) {
            eprintln!("[QMO] {} is not available: {error}", path.display());
            return Err(UNAVAILABLE.into());
        }
        let identity = identify(&path);
        Ok(Self { path, identity })
    }
}

pub fn name_of(path: &Path) -> String {
    path.file_name()
        .map_or_else(|| path.to_string_lossy(), |name| name.to_string_lossy())
        .to_string()
}

/// Absolute, with the system's separators and without a trailing one.
fn tidy(path: &Path) -> PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    absolute
        .components()
        .filter(|component| *component != Component::CurDir)
        .collect()
}

fn identify(path: &Path) -> Identity {
    let canonical = path
        .canonicalize()
        .ok()
        .map(|path| path.to_string_lossy().to_string());
    let (volume, index) = volume_and_index(path);
    identity_from(canonical, volume, index)
}

/// See [`Identity::file_id`].
pub fn file_id(path: &Path) -> Option<String> {
    let (volume, index) = volume_and_index(path);
    identity_from(None, volume, index).file_id
}

/// Zero means that the disk does not say. Each number counts on its own: the
/// root of a memory card (FAT) has a serial number but no index.
fn identity_from(canonical: Option<String>, volume: u64, index: u64) -> Identity {
    let volume = Some(volume).filter(|number| *number != 0);
    let index = Some(index).filter(|number| *number != 0);
    // Servers make up the serial number of a share, and may change it.
    let is_share = canonical
        .as_deref()
        .is_some_and(|path| path.starts_with(r"\\?\UNC\"));
    Identity {
        volume: volume.filter(|_| !is_share),
        file_id: volume
            .zip(index)
            .map(|(volume, index)| format!("{volume:x}:{index:x}")),
        canonical,
    }
}

#[cfg(windows)]
fn volume_and_index(path: &Path) -> (u64, u64) {
    winapi_util::Handle::from_path_any(path)
        .and_then(|handle| winapi_util::file::information(&handle))
        .map_or((0, 0), |information| {
            (information.volume_serial_number(), information.file_index())
        })
}

#[cfg(not(windows))]
fn volume_and_index(_path: &Path) -> (u64, u64) {
    (0, 0)
}

/// How well a remembered folder fits the one just reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Match {
    Same,
    /// The path is the same but another disk is there now.
    OtherVolume,
    Different,
}

pub fn compare(path: &str, known: &Identity, folder: &Folder) -> Match {
    let found = &folder.identity;
    let spellings = |path: &str, identity: &Identity| -> Vec<String> {
        [Some(path), identity.canonical.as_deref()]
            .into_iter()
            .flatten()
            .map(path_key)
            .collect()
    };
    let remembered = spellings(path, known);
    let reached = spellings(&folder.path.to_string_lossy(), found);
    if remembered.iter().any(|path| reached.contains(path)) {
        return match (known.volume, found.volume) {
            (Some(known), Some(found)) if known != found => Match::OtherVolume,
            _ => Match::Same,
        };
    }
    // `\\this-pc\photos` and `C:\photos`. The number alone could be a
    // leftover, so the remembered path has to lead to it today as well.
    let same_place = known.file_id.is_some()
        && known.file_id == found.file_id
        && Folder::probe(Path::new(path)).is_ok_and(|now| now.identity.file_id == found.file_id);
    if same_place {
        Match::Same
    } else {
        Match::Different
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(path: &str, volume: u64) -> Folder {
        Folder {
            path: PathBuf::from(path),
            identity: Identity {
                volume: Some(volume),
                ..Identity::default()
            },
        }
    }

    #[test]
    fn another_card_under_the_same_letter_is_another_folder() {
        let first = folder(r"E:\DCIM", 1);
        let second = folder(r"E:\DCIM", 2);
        assert_eq!(
            compare(r"E:\DCIM", &first.identity, &second),
            Match::OtherVolume
        );
        assert_eq!(compare(r"e:\dcim", &first.identity, &first), Match::Same);
        // Entries made before the folder was ever reached know no volume.
        assert_eq!(
            compare(r"E:\DCIM", &Identity::default(), &second),
            Match::Same
        );
    }

    /// There is no FAT disk to test with: its root answers with index 0.
    #[test]
    fn two_cards_opened_at_their_root_are_told_apart() {
        let card = |volume| Folder {
            path: PathBuf::from(r"E:\"),
            identity: identity_from(Some(r"\\?\E:\".into()), volume, 0),
        };
        let first = card(1);
        assert_eq!(first.identity.volume, Some(1));
        assert_eq!(first.identity.file_id, None);
        assert_eq!(
            compare(r"E:\", &first.identity, &card(2)),
            Match::OtherVolume
        );
        assert_eq!(compare(r"E:\", &first.identity, &card(1)), Match::Same);
        assert_eq!(identity_from(None, 0, 7), Identity::default());
    }

    #[test]
    fn a_mapped_letter_and_its_share_are_the_same_folder() {
        let mapped = Folder {
            path: PathBuf::from(r"Z:\album"),
            identity: Identity {
                canonical: Some(r"\\?\UNC\nas\photos\album".into()),
                ..Identity::default()
            },
        };
        assert_eq!(
            compare(r"\\NAS\photos\album", &Identity::default(), &mapped),
            Match::Same
        );
        assert_eq!(
            compare(r"\\nas\photos\album 2", &Identity::default(), &mapped),
            Match::Different
        );
    }

    #[test]
    fn a_folder_that_moved_away_is_not_recognised_by_its_number_alone() {
        let dir = tempfile::tempdir().unwrap();
        let reached = Folder::probe(dir.path()).unwrap();
        let missing = dir.path().join("gone").to_string_lossy().to_string();
        let known = Identity {
            canonical: None,
            ..reached.identity.clone()
        };
        assert_eq!(compare(&missing, &known, &reached), Match::Different);
    }

    #[test]
    fn a_file_or_a_missing_path_is_unavailable() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.jpg");
        fs::write(&file, b"x").unwrap();
        for path in [file, dir.path().join("missing")] {
            assert_eq!(Folder::probe(&path).unwrap_err(), UNAVAILABLE);
        }
    }
}
