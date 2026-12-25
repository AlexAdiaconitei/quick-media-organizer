use super::{blocking, with_state};
use crate::batch::desktop;
use crate::batch::runner::FfmpegEncoder;
use crate::batch::{BatchEstimate, BatchJobStatus, BatchPreset, BatchSettings, JobKind};
use crate::capabilities::CapabilityStore;
use crate::cut::{ChosenName, CutRequest};
use crate::media::{IMAGE_EXTENSIONS, VIDEO_EXTENSIONS};
use crate::models::MediaItem;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use tauri::{AppHandle, Manager, Runtime};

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
            .add_filter(
                "Photos and videos",
                &[IMAGE_EXTENSIONS, VIDEO_EXTENSIONS].concat(),
            )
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
        let cache = crate::app_paths::cache_dir(app)?.join("batch-estimates");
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

/// Adds a conversion to the queue and returns as soon as it is planned;
/// progress arrives through the events in [`desktop`]. Files that another job
/// is using are skipped. `jobs.fileInUse` means that they all are.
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

/// Adds a cut to the same queue. Everything else about it goes through the
/// commands and events of the other jobs.
#[tauri::command]
pub async fn start_cut_job<R: Runtime>(
    app: AppHandle<R>,
    request: CutRequest,
) -> Result<BatchJobStatus, String> {
    blocking(&app, "start_cut_job", move |app| {
        desktop::start_cut(app, &request)
    })
    .await
}

/// The names that the files of a cut would have, one per name wanted, and why
/// those that are not the wanted one had to change.
#[tauri::command]
pub async fn check_cut_names<R: Runtime>(
    app: AppHandle<R>,
    path: String,
    folder: Option<String>,
    exact: bool,
    names: Vec<String>,
) -> Result<Vec<ChosenName>, String> {
    blocking(&app, "check_cut_names", move |_| {
        let folder = folder.as_deref().map(Path::new);
        crate::cut::check_names(Path::new(&path), folder, exact, &names)
    })
    .await
}

/// Where the originals would be kept if a job replaced them.
#[tauri::command]
pub async fn get_backup_folders<R: Runtime>(
    app: AppHandle<R>,
    kind: JobKind,
    paths: Vec<String>,
) -> Result<Vec<String>, String> {
    blocking(&app, "get_backup_folders", move |app| {
        desktop::backup_folders(app, kind, &paths)
    })
    .await
}

/// Works for any job, also for one that is still waiting. The rest go on. One
/// that waits for its disk is over too, but what it had already done may only
/// be recorded when the disk is back.
#[tauri::command]
pub async fn cancel_batch_job<R: Runtime>(app: AppHandle<R>, job_id: String) -> Result<(), String> {
    blocking(&app, "cancel_batch_job", move |app| {
        desktop::cancel_job(app, &job_id)
    })
    .await
}

/// For a job with `waiting_for`. `jobs.folderAway` means that the folder is
/// still not there, and that nothing changed.
#[tauri::command]
pub async fn retry_batch_job<R: Runtime>(
    app: AppHandle<R>,
    job_id: String,
) -> Result<BatchJobStatus, String> {
    blocking(&app, "retry_batch_job", move |app| {
        desktop::retry_job(app, &job_id)
    })
    .await
}

/// Applies a finished job to the workspace it was started in. Safe to call
/// twice.
#[tauri::command]
pub async fn finalize_batch_job<R: Runtime>(
    app: AppHandle<R>,
    job_id: String,
) -> Result<desktop::FinalizedJob, String> {
    blocking(&app, "finalize_batch_job", move |app| {
        desktop::finalize_job(app, &job_id)
    })
    .await
}

/// In the order of the queue. Includes the last jobs that are over, so the
/// window can pick up where it was after a reload.
#[tauri::command]
pub async fn list_jobs<R: Runtime>(app: AppHandle<R>) -> Result<Vec<BatchJobStatus>, String> {
    blocking(&app, "list_jobs", |app| Ok(desktop::list_jobs(app))).await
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
