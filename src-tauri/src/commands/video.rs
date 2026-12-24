use super::wrap;
use crate::batch::runner::{FfmpegEncoder, MediaEncoder};
use crate::error_log::SharedErrorLog;
use crate::models::ActionResult;
use crate::state::SharedState;
use std::path::Path;
use tauri::State;

/// Building a proxy runs ffmpeg, which takes seconds on a large clip, so the
/// app-state mutex is released before that starts: holding it would freeze
/// every other command for the duration.
#[tauri::command]
pub fn resolve_video_preview(
    state: State<'_, SharedState>,
    path: String,
) -> Result<crate::models::VideoPreviewInfo, String> {
    let cache_dir = {
        let guard = state.lock().map_err(|e| e.to_string())?;
        guard.app_data_dir.join("video-previews")
    };
    Ok(crate::video::resolve_video_preview(
        Path::new(&path),
        &cache_dir,
    ))
}

#[tauri::command]
pub fn diagnose_media_file(path: String) -> Result<crate::models::MediaFileDiagnosis, String> {
    Ok(crate::media::diagnose_media_file(Path::new(&path)))
}

#[tauri::command]
pub fn trim_current_video(
    state: State<'_, SharedState>,
    log: State<'_, SharedErrorLog>,
    trim_start: f64,
    trim_end: f64,
) -> Result<ActionResult, String> {
    wrap(
        &log,
        "trim_current_video",
        state
            .lock()
            .map_err(|e| e.to_string())?
            .trim_current_video(trim_start, trim_end),
    )
}

/// Duration of one file, for the batch selection list.
#[tauri::command]
pub fn probe_video_duration(path: String) -> Result<Option<f64>, String> {
    let Ok(encoder) = FfmpegEncoder::locate() else {
        return Ok(None);
    };
    Ok(encoder.probe_duration(Path::new(&path)))
}
