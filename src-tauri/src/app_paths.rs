//! The only place that decides where the app keeps its own files.
//!
//! Setting `QMO_DATA_DIR` moves all of them into that folder, so a development
//! build or a test can run next to the installed app without touching its
//! settings, checkpoints, logs or caches:
//!
//! ```text
//! <QMO_DATA_DIR>/          what normally lives in the app data folder
//! <QMO_DATA_DIR>/cache/    what normally lives in the app cache folder
//! <QMO_DATA_DIR>/webview/  the WebView2 profile (Windows)
//! ```

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use tauri::{Manager, Runtime};

const DATA_DIR_VAR: &str = "QMO_DATA_DIR";
#[cfg(windows)]
const WEBVIEW_DIR_VAR: &str = "WEBVIEW2_USER_DATA_FOLDER";

/// The cache folder, for commands. Anything in it can be deleted.
pub struct CacheDir(pub PathBuf);

/// Previews lived in the data folder until 0.2.0, which on Windows can be
/// synchronised between computers. They are rebuilt when needed.
pub fn delete_old_previews(data_dir: &Path) {
    let _ = std::fs::remove_dir_all(data_dir.join("video-previews"));
}

pub fn data_dir<R: Runtime>(app: &impl Manager<R>) -> Result<PathBuf, String> {
    if let Some(root) = isolated_root()? {
        return Ok(root);
    }
    app.path()
        .app_data_dir()
        .map_err(|error| format!("Could not resolve app data folder: {error}"))
}

/// [`data_dir`] before the app exists, as Tauri works it out.
#[cfg(desktop)]
pub fn data_dir_for(identifier: &str) -> Result<PathBuf, String> {
    if let Some(root) = isolated_root()? {
        return Ok(root);
    }
    dirs::data_dir()
        .map(|dir| dir.join(identifier))
        .ok_or_else(|| "Could not resolve app data folder".into())
}

pub fn cache_dir<R: Runtime>(app: &impl Manager<R>) -> Result<PathBuf, String> {
    if let Some(root) = isolated_root()? {
        return Ok(root.join("cache"));
    }
    app.path()
        .app_cache_dir()
        .map_err(|error| format!("Could not resolve cache folder: {error}"))
}

/// Debug builds mirror their logs into `logs/` of the working directory. An
/// isolated instance does not: two of them started from the same checkout
/// would write to the same file.
pub fn debug_log_dir() -> Option<PathBuf> {
    if !cfg!(debug_assertions) || !matches!(isolated_root(), Ok(None)) {
        return None;
    }
    std::env::current_dir().ok().map(|cwd| cwd.join("logs"))
}

/// Gives an isolated instance its own WebView2 profile. Must run before the
/// first window exists. An explicit `WEBVIEW2_USER_DATA_FOLDER` wins.
pub fn isolate_webview() -> Result<(), String> {
    #[cfg(windows)]
    if let Some(root) = isolated_root()? {
        if std::env::var_os(WEBVIEW_DIR_VAR).is_none_or(|value| value.is_empty()) {
            std::env::set_var(WEBVIEW_DIR_VAR, root.join("webview"));
        }
    }
    Ok(())
}

fn isolated_root() -> Result<Option<PathBuf>, String> {
    parse_root(std::env::var_os(DATA_DIR_VAR))
}

/// A value that cannot be used is an error, never a silent fallback to the
/// real folders: whoever set the variable is counting on not touching them.
fn parse_root(value: Option<OsString>) -> Result<Option<PathBuf>, String> {
    match value {
        None => Ok(None),
        Some(value) if value.is_empty() => Ok(None),
        Some(value) => std::path::absolute(&value)
            .map(Some)
            .map_err(|error| format!("{DATA_DIR_VAR} is not a usable path: {error}")),
    }
}

#[cfg(test)]
mod tests {
    use super::parse_root;
    use std::path::Path;

    /// The lock would protect nothing on any other folder.
    #[cfg(desktop)]
    #[test]
    fn the_data_folder_is_the_same_before_and_after_the_app_exists() {
        let app = tauri::test::mock_app();
        let identifier = &app.config().identifier;
        assert_eq!(
            super::data_dir_for(identifier),
            super::data_dir(&app.handle().clone())
        );
    }

    #[test]
    fn unset_or_empty_keeps_the_default_folders() {
        assert_eq!(parse_root(None), Ok(None));
        assert_eq!(parse_root(Some("".into())), Ok(None));
    }

    #[test]
    fn an_absolute_folder_is_used_as_is() {
        let dir = std::env::temp_dir().join("qmo-data");
        assert_eq!(parse_root(Some(dir.clone().into())), Ok(Some(dir)));
    }

    #[test]
    fn a_relative_folder_is_anchored_to_the_working_directory() {
        let root = parse_root(Some("qmo-data".into())).unwrap().unwrap();
        assert!(root.is_absolute());
        assert!(root.ends_with(Path::new("qmo-data")));
    }
}
