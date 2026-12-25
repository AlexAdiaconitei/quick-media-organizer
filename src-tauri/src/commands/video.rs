use super::blocking;
use crate::batch::runner::{FfmpegEncoder, MediaEncoder};
use crate::cut::MediaProbe;
use crate::models::{ActionResult, MediaFileDiagnosis, VideoPreviewInfo, VideoPreviewMode};
use crate::preview::{StripFrame, VideoPreviews, Waveform};
use crate::state::SharedState;
use std::path::Path;
use tauri::{AppHandle, Manager, Runtime};

/// Starts showing a video: everything that was being made for the previous one
/// stops. `id` is chosen by the window, and names it in the calls and events
/// that follow. `hevc` is whether the webview plays HEVC at all.
#[tauri::command]
pub async fn resolve_video_preview<R: Runtime>(
    app: AppHandle<R>,
    id: String,
    path: String,
    hevc: bool,
) -> Result<VideoPreviewInfo, String> {
    with_previews(&app, "resolve_video_preview", move |previews| {
        Ok(previews.open(id, Path::new(&path), hevc))
    })
    .await
}

/// The webview could not play `failed`: makes the next thing worth trying and
/// tells about it in `video-preview` events. `hevc` is whether the webview
/// plays HEVC at all.
#[tauri::command]
pub async fn fall_back_video_preview<R: Runtime>(
    app: AppHandle<R>,
    id: String,
    failed: VideoPreviewMode,
    hevc: bool,
) -> Result<(), String> {
    with_previews(&app, "fall_back_video_preview", move |previews| {
        previews.fall_back(&id, failed, hevc);
        Ok(())
    })
    .await
}

/// The user is waiting for this second of a light version in progress.
#[tauri::command]
pub async fn focus_video_preview<R: Runtime>(
    app: AppHandle<R>,
    id: String,
    seconds: f64,
) -> Result<(), String> {
    with_previews(&app, "focus_video_preview", move |previews| {
        previews.focus(&id, seconds);
        Ok(())
    })
    .await
}

/// Stops making the copy. What there is can still be watched.
#[tauri::command]
pub async fn cancel_video_preview<R: Runtime>(app: AppHandle<R>, id: String) -> Result<(), String> {
    with_previews(&app, "cancel_video_preview", move |previews| {
        previews.cancel(&id);
        Ok(())
    })
    .await
}

/// The video is no longer on screen.
#[tauri::command]
pub async fn close_video_preview<R: Runtime>(app: AppHandle<R>, id: String) -> Result<(), String> {
    with_previews(&app, "close_video_preview", move |previews| {
        previews.close(&id);
        Ok(())
    })
    .await
}

/// Frames for the timeline. The ones without a file yet arrive in
/// `video-strip` events.
#[tauri::command]
pub async fn request_filmstrip<R: Runtime>(
    app: AppHandle<R>,
    id: String,
) -> Result<Vec<StripFrame>, String> {
    with_previews(&app, "request_filmstrip", move |previews| {
        previews.filmstrip(&id)
    })
    .await
}

/// Answers when it is ready, or with nothing if the video changed meanwhile.
#[tauri::command]
pub async fn get_waveform<R: Runtime>(
    app: AppHandle<R>,
    id: String,
) -> Result<Option<Waveform>, String> {
    with_previews(&app, "get_waveform", move |previews| previews.waveform(&id)).await
}

async fn with_previews<R: Runtime, T: Send + 'static>(
    app: &AppHandle<R>,
    command: &'static str,
    work: impl FnOnce(&VideoPreviews) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    blocking(app, command, move |app| work(&app.state::<VideoPreviews>())).await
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
