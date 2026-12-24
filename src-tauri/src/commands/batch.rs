use super::{blocking, with_state};
use crate::batch::desktop;
use crate::batch::runner::{FfmpegEncoder, SharedBatchState};
use crate::batch::{BatchEstimate, BatchJobStatus, BatchPreset, BatchSettings};
use crate::capabilities::CapabilityStore;
use crate::models::{FrontendState, MediaItem};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use tauri::{AppHandle, Manager, Runtime, State};

const MEDIA_FILTER_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "png", "webp", "gif", "heic", "heif", "bmp", "tiff", "tif", "mp4", "mov", "m4v",
    "avi", "mkv", "3gp",
];

/// Metadata for files picked outside the open album.
#[tauri::command]
pub async fn describe_media_paths<R: Runtime>(
    app: AppHandle<R>,
    paths: Vec<String>,
) -> Result<Vec<MediaItem>, String> {
    blocking(&app, "describe_media_paths", move |_| {
        Ok(paths
            .iter()
            .filter(|path| Path::new(path).is_file())
            .map(|path| {
                let mut item =
                    crate::media::build_media_item_from_paths(std::slice::from_ref(path));
                crate::media::enrich_item_metadata(&mut item);
                item
            })
            .collect())
    })
    .await
}

#[tauri::command]
pub async fn pick_media_files<R: Runtime>(app: AppHandle<R>) -> Result<Vec<String>, String> {
    use tauri_plugin_dialog::DialogExt;

    blocking(&app, "pick_media_files", |app| {
        let files = app
            .dialog()
            .file()
            .add_filter("Photos and videos", MEDIA_FILTER_EXTENSIONS)
            .blocking_pick_files();
        Ok(files
            .unwrap_or_default()
            .into_iter()
            .map(|file| file.to_string())
            .collect())
    })
    .await
}

#[tauri::command]
pub async fn get_batch_presets<R: Runtime>(app: AppHandle<R>) -> Result<Vec<BatchPreset>, String> {
    with_state(&app, "get_batch_presets", |state| Ok(state.batch_presets())).await
}

#[tauri::command]
pub async fn save_batch_preset<R: Runtime>(
    app: AppHandle<R>,
    preset: BatchPreset,
) -> Result<Vec<BatchPreset>, String> {
    with_state(&app, "save_batch_preset", |state| {
        state.save_batch_preset(preset)
    })
    .await
}

#[tauri::command]
pub async fn delete_batch_preset<R: Runtime>(
    app: AppHandle<R>,
    id: String,
) -> Result<Vec<BatchPreset>, String> {
    with_state(&app, "delete_batch_preset", move |state| {
        state.delete_batch_preset(&id)
    })
    .await
}

#[tauri::command]
pub async fn get_last_batch_settings<R: Runtime>(
    app: AppHandle<R>,
) -> Result<Option<BatchSettings>, String> {
    with_state(&app, "get_last_batch_settings", |state| {
        Ok(state.app_settings.last_batch_settings.clone())
    })
    .await
}

#[tauri::command]
pub async fn estimate_batch_size<R: Runtime>(
    app: AppHandle<R>,
    paths: Vec<String>,
    settings: BatchSettings,
) -> Result<BatchEstimate, String> {
    blocking(&app, "estimate_batch_size", move |app| {
        if paths.is_empty() {
            return Err("Select at least one photo or video.".into());
        }
        let encoder = FfmpegEncoder::locate()?;
        let capabilities = app.state::<CapabilityStore>().get()?;
        let cache = app
            .path()
            .app_cache_dir()
            .map_err(|error| format!("Could not resolve cache folder: {error}"))?
            .join("batch-estimates");
        crate::batch::estimate::estimate_batch(
            &paths,
            &settings,
            &capabilities,
            &encoder,
            &cache,
            &AtomicBool::new(false),
        )
    })
    .await
}

/// Returns as soon as the job is planned; progress arrives through events.
#[tauri::command]
pub async fn start_batch_job<R: Runtime>(
    app: AppHandle<R>,
    paths: Vec<String>,
    settings: BatchSettings,
) -> Result<BatchJobStatus, String> {
    blocking(&app, "start_batch_job", move |app| {
        desktop::start_job(app, paths, settings)
    })
    .await
}

#[tauri::command]
pub fn cancel_batch_job(batch: State<'_, SharedBatchState>, job_id: String) -> Result<(), String> {
    batch.lock().map_err(|e| e.to_string())?.cancel(&job_id)
}

#[tauri::command]
pub fn get_batch_job(
    batch: State<'_, SharedBatchState>,
    job_id: String,
) -> Result<BatchJobStatus, String> {
    batch
        .lock()
        .map_err(|e| e.to_string())?
        .snapshot(&job_id)
        .ok_or_else(|| format!("Unknown batch job: {job_id}"))
}

/// Applies a finished job to the open session. Safe to call twice.
#[tauri::command]
pub async fn finalize_batch_job<R: Runtime>(
    app: AppHandle<R>,
    job_id: String,
) -> Result<FrontendState, String> {
    blocking(&app, "finalize_batch_job", move |app| {
        desktop::finalize_job(app, &job_id)
    })
    .await
}

/// Lists the media in a folder for a batch run, without opening it as an
/// album (no session file is written). `exclude_dirs` keeps a previous run's
/// output from being fed back in.
#[tauri::command]
pub async fn scan_folder_media<R: Runtime>(
    app: AppHandle<R>,
    path: String,
    recursive: bool,
    exclude_dirs: Vec<String>,
    exclude_dir_names: Vec<String>,
) -> Result<Vec<MediaItem>, String> {
    blocking(&app, "scan_folder_media", move |_| {
        let root = PathBuf::from(&path);
        if !root.is_dir() {
            return Err(format!("{path} is not a folder."));
        }

        let excluded: Vec<PathBuf> = exclude_dirs
            .iter()
            .filter(|dir| !dir.trim().is_empty())
            .map(PathBuf::from)
            .collect();
        // Output subfolders live *under* the scanned root, one per source
        // folder, so they can only be excluded by name: a recursive scan
        // would otherwise queue everything the last run just produced.
        let excluded_names: Vec<String> = exclude_dir_names
            .iter()
            .map(|name| name.trim().to_lowercase())
            .filter(|name| !name.is_empty())
            .collect();

        let items = crate::media::scan_folder(&root, recursive)?;
        Ok(items
            .into_iter()
            .filter(|item| {
                !item.paths.iter().any(|file| {
                    let file = Path::new(file);
                    excluded
                        .iter()
                        .any(|dir| crate::path_util::is_path_inside_root(dir, file))
                        || is_under_named_dir(&root, file, &excluded_names)
                })
            })
            .collect())
    })
    .await
}

/// True when any folder between `root` and `file` carries an excluded name.
/// Only the part below the root is inspected: a user whose album happens to
/// sit in `D:/_optimized` still gets their files.
fn is_under_named_dir(root: &Path, file: &Path, names: &[String]) -> bool {
    if names.is_empty() {
        return false;
    }
    let Ok(relative) = file.strip_prefix(root) else {
        return false;
    };
    let mut components: Vec<_> = relative.components().collect();
    components.pop(); // The file name itself is not a folder.
    components
        .iter()
        .any(|component| names.contains(&component.as_os_str().to_string_lossy().to_lowercase()))
}

/// The job currently registered, if any. Lets the panel re-attach to a run
/// that survived a window reload.
#[tauri::command]
pub async fn get_active_batch_job<R: Runtime>(
    app: AppHandle<R>,
) -> Result<Option<BatchJobStatus>, String> {
    blocking(&app, "get_active_batch_job", |app| desktop::active_job(app)).await
}

#[cfg(test)]
mod tests {
    use super::is_under_named_dir;
    use std::path::Path;

    #[test]
    fn an_output_subfolder_is_excluded_at_any_depth() {
        let root = Path::new("D:/camera");
        let names = vec!["_optimized".to_string()];

        assert!(is_under_named_dir(
            root,
            Path::new("D:/camera/_optimized/a.jpg"),
            &names
        ));
        // Case does not match on Windows, and depth must not matter.
        assert!(is_under_named_dir(
            root,
            Path::new("D:/camera/trip/_Optimized/a.jpg"),
            &names
        ));
        assert!(!is_under_named_dir(
            root,
            Path::new("D:/camera/trip/a.jpg"),
            &names
        ));
        // A file *named* like the folder is still a file to convert.
        assert!(!is_under_named_dir(
            root,
            Path::new("D:/camera/_optimized.jpg"),
            &names
        ));
        // The root itself is never inspected: an album can live anywhere.
        assert!(!is_under_named_dir(
            Path::new("D:/_optimized"),
            Path::new("D:/_optimized/a.jpg"),
            &names
        ));
        assert!(!is_under_named_dir(root, Path::new("D:/camera/a.jpg"), &[]));
    }
}
