use super::{blocking, with_state};
use crate::batch::runner::{FfmpegEncoder, MediaEncoder};
use crate::cut::MediaProbe;
use crate::models::{ActionResult, MediaFileDiagnosis, VideoPreviewInfo};
use crate::state::SharedState;
use std::path::Path;
use tauri::{AppHandle, Manager, Runtime};

/// Building a proxy runs ffmpeg, which takes seconds on a large clip, so the
/// app state is released before that starts.
#[tauri::command]
pub async fn resolve_video_preview<R: Runtime>(
    app: AppHandle<R>,
    path: String,
) -> Result<VideoPreviewInfo, String> {
    let cache_dir = with_state(&app, "resolve_video_preview", |state| {
        Ok(state.app_data_dir.join("video-previews"))
    })
    .await?;
    blocking(&app, "resolve_video_preview", move |_| {
        Ok(crate::video::resolve_video_preview(
            Path::new(&path),
            &cache_dir,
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

#[tauri::command]
pub async fn probe_media<R: Runtime>(
    app: AppHandle<R>,
    path: String,
) -> Result<MediaProbe, String> {
    blocking(&app, "probe_media", move |_| {
        crate::cut::probe_media(Path::new(&path))
    })
    .await
}

/// Where a part marked at `at_ms` would really start in a fast cut.
#[tauri::command]
pub async fn keyframe_before<R: Runtime>(
    app: AppHandle<R>,
    path: String,
    at_ms: u64,
) -> Result<u64, String> {
    blocking(&app, "keyframe_before", move |_| {
        crate::cut::keyframe_before(Path::new(&path), at_ms)
    })
    .await
}
