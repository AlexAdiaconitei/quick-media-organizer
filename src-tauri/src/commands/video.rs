use super::blocking;
use crate::app_paths::CacheDir;
use crate::batch::runner::{FfmpegEncoder, MediaEncoder};
use crate::models::{ActionResult, MediaFileDiagnosis, VideoPreviewInfo};
use crate::state::SharedState;
use std::path::Path;
use tauri::{AppHandle, Manager, Runtime};

/// Building a proxy runs ffmpeg, which takes seconds on a large clip, so this
/// never holds the app state.
#[tauri::command]
pub async fn resolve_video_preview<R: Runtime>(
    app: AppHandle<R>,
    path: String,
) -> Result<VideoPreviewInfo, String> {
    blocking(&app, "resolve_video_preview", move |app| {
        Ok(crate::video::resolve_video_preview(
            Path::new(&path),
            &app.state::<CacheDir>().0.join("previews"),
        ))
    })
    .await
}

#[tauri::command]
pub async fn diagnose_media_file<R: Runtime>(
    app: AppHandle<R>,
    path: String,
) -> Result<MediaFileDiagnosis, String> {
    blocking(&app, "diagnose_media_file", move |_| {
        Ok(crate::media::diagnose_media_file(Path::new(&path)))
    })
    .await
}

#[tauri::command]
pub async fn trim_current_video<R: Runtime>(
    app: AppHandle<R>,
    trim_start: f64,
    trim_end: f64,
) -> Result<ActionResult, String> {
    blocking(&app, "trim_current_video", move |app| {
        crate::trim::trim_current_video(&app.state::<SharedState>(), trim_start, trim_end)
    })
    .await
}

/// Duration of one file, for the batch selection list.
#[tauri::command]
pub async fn probe_video_duration<R: Runtime>(
    app: AppHandle<R>,
    path: String,
) -> Result<Option<f64>, String> {
    blocking(&app, "probe_video_duration", move |_| {
        let Ok(encoder) = FfmpegEncoder::locate() else {
            return Ok(None);
        };
        Ok(encoder.probe_duration(Path::new(&path)))
    })
    .await
}
