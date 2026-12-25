//! Sessions store paths relative to the album, with `/`, so the album can be
//! moved or change drive letter. In memory they are always absolute.
//!
//! Anything outside the album (a batch can replace files elsewhere) stays
//! absolute on disk too.

use crate::models::{SessionData, UndoAction};
use std::path::{Path, PathBuf};

/// The album itself, as a relative path.
const ROOT: &str = ".";

/// Same folder or not, going by the text alone.
pub fn path_key(path: &str) -> String {
    let parts = split(path);
    if is_windows_path(path) {
        parts.join("/").to_lowercase()
    } else {
        parts.join("/")
    }
}

pub fn same_path(left: &str, right: &str) -> bool {
    path_key(left) == path_key(right)
}

/// `B:photo.jpg` is not one: elsewhere that is a plain file name.
pub fn is_windows_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    path.starts_with(r"\\")
        || (bytes.len() > 1
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && matches!(bytes.get(2), None | Some(b'/' | b'\\')))
}

/// Splits an absolute path from either family of systems: an external drive
/// can carry a session from Windows to a Mac.
fn split(path: &str) -> Vec<String> {
    if !is_windows_path(path) {
        return path
            .trim_end_matches('/')
            .split('/')
            .map(str::to_string)
            .collect();
    }
    let plain = match path.strip_prefix(r"\\?\") {
        Some(rest) => match rest.strip_prefix(r"UNC\") {
            Some(share) => format!(r"\\{share}"),
            None => rest.to_string(),
        },
        None => path.to_string(),
    };
    plain
        .replace('\\', "/")
        .trim_end_matches('/')
        .split('/')
        .map(str::to_string)
        .collect()
}

pub fn to_relative(root: &str, path: &str) -> Option<String> {
    let (root_parts, parts) = (split(root), split(path));
    let ignore_case = is_windows_path(root);
    let inside = parts.len() >= root_parts.len()
        && root_parts.iter().zip(&parts).all(|(left, right)| {
            left == right || (ignore_case && left.to_lowercase() == right.to_lowercase())
        });
    let rest: Vec<&str> = parts
        .get(root_parts.len()..)
        .filter(|_| inside)?
        .iter()
        .map(String::as_str)
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    if rest.contains(&"..") {
        return None;
    }
    Some(if rest.is_empty() {
        ROOT.to_string()
    } else {
        rest.join("/")
    })
}

pub fn is_inside(root: &Path, path: &str) -> bool {
    to_relative(&root.to_string_lossy(), path).is_some()
}

/// Where `path` is after its album moved from `old_root` to `new_root`.
/// Anything outside the album stays where it was.
pub fn rebase(old_root: &str, new_root: &Path, path: &str) -> String {
    match to_relative(old_root, path) {
        Some(relative) => to_absolute(new_root, &relative),
        None => path.to_string(),
    }
}

pub fn to_absolute(root: &Path, stored: &str) -> String {
    if Path::new(stored).is_absolute() || is_windows_path(stored) {
        return stored.to_string();
    }
    if stored == ROOT {
        return root.to_string_lossy().to_string();
    }
    let mut path = PathBuf::from(root);
    path.extend(stored.split('/'));
    path.to_string_lossy().to_string()
}

/// `session` as it is stored. `folder_path` stays absolute: it is what rebuilds
/// a lost registry.
pub fn relative_session(session: &SessionData) -> SessionData {
    let root = &session.folder_path;
    map_paths(session, |path| {
        to_relative(root, path).unwrap_or_else(|| path.to_string())
    })
}

/// A stored session, or one from 0.2.0 with absolute paths, placed at `root`.
pub fn session_at(root: &Path, stored: &SessionData) -> SessionData {
    let relative = relative_session(stored);
    let mut session = map_paths(&relative, |path| to_absolute(root, path));
    session.folder_path = root.to_string_lossy().to_string();
    session
}

fn map_paths(session: &SessionData, map: impl Fn(&str) -> String) -> SessionData {
    let list = |paths: &[String]| paths.iter().map(|path| map(path)).collect::<Vec<_>>();
    let mut mapped = session.clone();
    mapped.current_item_paths = list(&session.current_item_paths);
    mapped.processed_paths = list(&session.processed_paths);
    if let Some(order) = &mut mapped.queue_order {
        order.seen = list(&order.seen);
        if let Some(resumed) = &mut order.resumed_at {
            resumed.path = map(&resumed.path);
        }
    }
    // Keys are "<folder>|<base name>", and a base name cannot contain "|".
    mapped.counter_map = session
        .counter_map
        .iter()
        .map(|(key, count)| match key.rsplit_once('|') {
            Some((folder, base)) => (format!("{}|{base}", map(folder)), *count),
            None => (key.clone(), *count),
        })
        .collect();
    for action in &mut mapped.undo_stack {
        let (moves, focus_paths) = match action {
            UndoAction::Rename {
                moves, focus_paths, ..
            }
            | UndoAction::Trash {
                moves, focus_paths, ..
            }
            | UndoAction::MoveToFolder {
                moves, focus_paths, ..
            }
            | UndoAction::LegacyFlattenToRoot {
                moves, focus_paths, ..
            }
            | UndoAction::TrimVideo {
                moves, focus_paths, ..
            } => (moves, focus_paths),
            UndoAction::ConvertMedia {
                moves,
                focus_paths,
                remove_paths,
                ..
            } => {
                *remove_paths = list(remove_paths);
                (moves, focus_paths)
            }
            UndoAction::Block {
                moves,
                focus_paths,
                processed,
                created,
                ..
            } => {
                *processed = list(processed);
                *created = list(created);
                (moves, focus_paths)
            }
        };
        *focus_paths = list(focus_paths);
        for pair in moves {
            pair.from = map(&pair.from);
            pair.to = map(&pair.to);
        }
    }
    mapped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_inside_the_album_become_relative() {
        let relative = |root: &str, path: &str| to_relative(root, path);
        assert_eq!(
            relative(r"C:\Album", r"C:\Album\trips/lisbon\a.jpg").as_deref(),
            Some("trips/lisbon/a.jpg")
        );
        assert_eq!(relative("D:\\", r"D:\a.jpg").as_deref(), Some("a.jpg"));
        assert_eq!(relative(r"C:\Album", r"C:\Album").as_deref(), Some("."));
        assert_eq!(
            relative("/photos/album", "/photos/album/a\\b.jpg").as_deref(),
            Some("a\\b.jpg")
        );
        // The same folder, spelled differently.
        assert_eq!(
            relative(r"c:\ÁLBUM", r"\\?\C:\álbum\a.jpg").as_deref(),
            Some("a.jpg")
        );
        assert_eq!(
            relative(r"\\nas\share\album", r"\\?\UNC\NAS\share\album\a.jpg").as_deref(),
            Some("a.jpg")
        );
    }

    #[test]
    fn paths_outside_the_album_stay_as_they_are() {
        assert_eq!(to_relative(r"C:\Album", r"C:\Album 2\a.jpg"), None);
        assert_eq!(to_relative(r"C:\Album", r"D:\Album\a.jpg"), None);
        assert_eq!(to_relative(r"C:\Album", r"C:\Album\..\a.jpg"), None);
        assert_eq!(to_relative("/photos/Album", "/photos/album/a.jpg"), None);
        assert_eq!(
            to_absolute(Path::new("/new"), r"D:\elsewhere\a.jpg"),
            r"D:\elsewhere\a.jpg"
        );
    }

    #[test]
    fn a_path_is_rebuilt_the_way_a_scan_spells_it() {
        let root = std::env::temp_dir().join("album");
        let scanned = root.join("trips").join("a.jpg");
        assert_eq!(to_absolute(&root, "trips/a.jpg"), scanned.to_string_lossy());
        assert_eq!(to_absolute(&root, "."), root.to_string_lossy());
    }
}
