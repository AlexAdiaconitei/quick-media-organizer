use super::wrap;
use crate::error_log::SharedErrorLog;
use crate::models::{ActionResult, FrontendState};
use crate::state::SharedState;
use tauri::State;

#[tauri::command]
pub fn rename_current(
    state: State<'_, SharedState>,
    log: State<'_, SharedErrorLog>,
    name: String,
) -> Result<ActionResult, String> {
    wrap(
        &log,
        "rename_current",
        state
            .lock()
            .map_err(|e| e.to_string())?
            .rename_current(&name),
    )
}

#[tauri::command]
pub fn trash_current(
    state: State<'_, SharedState>,
    log: State<'_, SharedErrorLog>,
) -> Result<ActionResult, String> {
    wrap(
        &log,
        "trash_current",
        state.lock().map_err(|e| e.to_string())?.trash_current(),
    )
}

#[tauri::command]
pub fn move_current_to_folder(
    state: State<'_, SharedState>,
    log: State<'_, SharedErrorLog>,
    folder: String,
    name: Option<String>,
) -> Result<ActionResult, String> {
    wrap(
        &log,
        "move_current_to_folder",
        state
            .lock()
            .map_err(|e| e.to_string())?
            .move_current_to_folder(Some(folder), name),
    )
}

#[tauri::command]
pub fn skip_current(state: State<'_, SharedState>, delta: i32) -> Result<FrontendState, String> {
    let mut guard = state.lock().map_err(|e| e.to_string())?;
    guard.skip(delta)?;
    Ok(guard.to_frontend_state())
}

#[tauri::command]
pub fn undo_last(
    state: State<'_, SharedState>,
    log: State<'_, SharedErrorLog>,
) -> Result<ActionResult, String> {
    wrap(
        &log,
        "undo_last",
        state.lock().map_err(|e| e.to_string())?.undo_last(),
    )
}

#[tauri::command]
pub fn set_armed_folder(
    state: State<'_, SharedState>,
    folder: Option<String>,
) -> Result<FrontendState, String> {
    let mut guard = state.lock().map_err(|e| e.to_string())?;
    guard.set_armed_folder(folder)?;
    Ok(guard.to_frontend_state())
}

#[tauri::command]
pub fn toggle_favorite_folder(
    state: State<'_, SharedState>,
    folder: String,
) -> Result<FrontendState, String> {
    let mut guard = state.lock().map_err(|e| e.to_string())?;
    guard.toggle_favorite(&folder)?;
    Ok(guard.to_frontend_state())
}
