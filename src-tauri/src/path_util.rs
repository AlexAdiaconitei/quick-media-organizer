use std::path::{Path, PathBuf};

pub const APP_FOLDER_NAME: &str = ".quick-media-organizer";
pub const LEGACY_APP_FOLDER_NAME: &str = ".quick-photo-organizer";
/// Half-written results that sit next to the user's files while ffmpeg works.
pub const TRIM_TEMP_PREFIX: &str = ".trim-tmp-";
pub const BATCH_TEMP_PREFIX: &str = ".qmo-tmp-";
/// Results on their way out while the originals come back.
pub const UNDO_TEMP_PREFIX: &str = ".qmo-undo-";
/// Originals on their way out while their replacement comes in. After a crash,
/// one of these can be the only copy.
pub const REPLACING_PREFIX: &str = ".qmo-replacing-";
/// Files of a block that wait for a name that another one still has.
pub const MOVING_PREFIX: &str = ".qmo-moving-";
/// Everything the app may leave next to the user's files.
pub const OWN_FILE_PREFIXES: [&str; 5] = [
    TRIM_TEMP_PREFIX,
    BATCH_TEMP_PREFIX,
    UNDO_TEMP_PREFIX,
    REPLACING_PREFIX,
    MOVING_PREFIX,
];
pub const IGNORED_FOLDER_NAMES: &[&str] = &["_deleted", APP_FOLDER_NAME, LEGACY_APP_FOLDER_NAME];

/// Shortens `stem` so that, followed by `rest` more characters, it is still a
/// valid file name.
pub fn shorten_stem(stem: &str, rest: usize) -> &str {
    /// Characters of UTF-16 in Windows and macOS; elsewhere, bytes.
    const LONGEST: usize = 255;
    let width = |letter: char| {
        if cfg!(any(windows, target_os = "macos")) {
            letter.len_utf16()
        } else {
            letter.len_utf8()
        }
    };
    let mut room = LONGEST.saturating_sub(rest);
    let end = stem.char_indices().find(|(_, letter)| {
        let fits = width(*letter) <= room;
        room = room.saturating_sub(width(*letter));
        !fits
    });
    end.map_or(stem, |(at, _)| stem[..at].trim_end())
}

/// The name of `path` after `prefix`, shortened if it would not fit.
pub fn prefixed_name(prefix: &str, path: &Path) -> String {
    let extension = path.extension().unwrap_or_default().to_string_lossy();
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let stem = shorten_stem(&stem, prefix.len() + extension.len() + 1);
    match &*extension {
        "" => format!("{prefix}{stem}"),
        extension => format!("{prefix}{stem}.{extension}"),
    }
}

pub fn normalize_rel_folder(input: &str) -> String {
    input.trim().replace('\\', "/")
}

pub fn validate_rel_folder(root: &Path, rel: &str) -> Result<String, String> {
    let rel = normalize_rel_folder(rel);
    if rel.is_empty() {
        return Err("Choose a folder first.".into());
    }

    if rel.starts_with('/') || rel.starts_with('\\') {
        return Err("Folder path must be relative to the open album.".into());
    }

    if rel.contains(':') {
        return Err("Invalid folder path.".into());
    }

    for part in rel.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return Err("Folder path cannot contain '..'.".into());
        }
        if IGNORED_FOLDER_NAMES.contains(&part) {
            return Err(format!("Cannot use '{part}' as a destination folder."));
        }
    }

    let dest = root.join(&rel);
    let canonical_root = root
        .canonicalize()
        .map_err(|e| format!("Cannot resolve album folder: {e}"))?;
    let canonical_dest = dest
        .canonicalize()
        .or_else(|_| {
            let mut probe = dest.clone();
            while !probe.exists() {
                if !probe.pop() {
                    break;
                }
            }
            if probe.exists() {
                probe.canonicalize()
            } else {
                canonical_root
                    .join(&rel)
                    .parent()
                    .map(|p| p.to_path_buf())
                    .unwrap_or_else(|| canonical_root.clone())
                    .canonicalize()
            }
        })
        .map_err(|e| format!("Invalid folder path: {e}"))?;

    if !canonical_dest.starts_with(&canonical_root) {
        return Err("Folder path must stay inside the open album.".into());
    }

    Ok(rel)
}

pub fn resolve_dest_dir(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let rel = validate_rel_folder(root, rel)?;
    // Joined part by part so it reads like a scanned path: the paths built
    // from it are compared as text.
    let parts = rel
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".");
    Ok(parts.fold(root.to_path_buf(), |path, part| path.join(part)))
}

pub fn is_path_inside_root(root: &Path, path: &Path) -> bool {
    let Ok(root_canon) = root.canonicalize() else {
        return false;
    };
    let Ok(path_canon) = path.canonicalize() else {
        return path.starts_with(root);
    };
    path_canon.starts_with(&root_canon)
}
