use super::wrap;
use crate::error_log::SharedErrorLog;
use crate::models::{FrontendState, MediaItem, RenameMode, SortMode};
use crate::state::SharedState;
use std::path::PathBuf;
use tauri::{AppHandle, State};

#[tauri::command]
pub async fn pick_folder(app: AppHandle) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;

    let folder = app.dialog().file().blocking_pick_folder();

    Ok(folder.map(|p| p.to_string()))
}

#[tauri::command]
pub fn open_folder(
    state: State<'_, SharedState>,
    log: State<'_, SharedErrorLog>,
    path: String,
) -> Result<FrontendState, String> {
    wrap(
        &log,
        "open_folder",
        (|| {
            let mut guard = state.lock().map_err(|e| e.to_string())?;
            guard.open_folder(PathBuf::from(path))?;
            let (session_reset, resume_from, subfolder_media_count) =
                guard.take_transient_open_notices();
            let mut frontend = guard.to_frontend_state();
            frontend.session_reset = session_reset;
            frontend.resume_from = resume_from;
            frontend.subfolder_media_count = subfolder_media_count;
            Ok(frontend)
        })(),
    )
}

#[tauri::command]
pub fn get_state(state: State<'_, SharedState>) -> Result<FrontendState, String> {
    Ok(state.lock().map_err(|e| e.to_string())?.to_frontend_state())
}

#[tauri::command]
pub fn dismiss_session_complete(state: State<'_, SharedState>) -> Result<FrontendState, String> {
    let mut guard = state.lock().map_err(|e| e.to_string())?;
    guard.dismiss_session_complete()?;
    Ok(guard.to_frontend_state())
}

#[tauri::command]
pub fn restart_queue(state: State<'_, SharedState>) -> Result<FrontendState, String> {
    let mut guard = state.lock().map_err(|e| e.to_string())?;
    guard.restart_queue()?;
    Ok(guard.to_frontend_state())
}

#[tauri::command]
pub fn set_options(
    state: State<'_, SharedState>,
    sort_mode: SortMode,
    scan_recursive: bool,
    rename_mode: RenameMode,
) -> Result<FrontendState, String> {
    let mut guard = state.lock().map_err(|e| e.to_string())?;
    guard.set_options(sort_mode, scan_recursive, rename_mode)?;
    Ok(guard.to_frontend_state())
}

#[tauri::command]
pub fn list_queue_items(state: State<'_, SharedState>) -> Result<Vec<MediaItem>, String> {
    Ok(state.lock().map_err(|e| e.to_string())?.list_items())
}
