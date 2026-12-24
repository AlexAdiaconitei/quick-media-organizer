use super::wrap;
use crate::error_log::SharedErrorLog;
use crate::models::{AppSettings, LayoutMode};
use crate::state::SharedState;
use tauri::State;

#[tauri::command]
pub fn get_app_settings(
    state: State<'_, SharedState>,
    log: State<'_, SharedErrorLog>,
) -> Result<AppSettings, String> {
    wrap(
        &log,
        "get_app_settings",
        state
            .lock()
            .map_err(|e| e.to_string())
            .map(|g| g.app_settings.clone()),
    )
}

#[tauri::command]
pub fn complete_first_run(state: State<'_, SharedState>) -> Result<(), String> {
    state
        .lock()
        .map_err(|e| e.to_string())?
        .complete_first_run()
}

#[tauri::command]
pub fn set_locale(state: State<'_, SharedState>, locale: String) -> Result<(), String> {
    state.lock().map_err(|e| e.to_string())?.set_locale(locale)
}

#[tauri::command]
pub fn set_ui_preferences(
    state: State<'_, SharedState>,
    layout_mode: LayoutMode,
    show_metadata: bool,
    video_with_sound: bool,
) -> Result<AppSettings, String> {
    state.lock().map_err(|e| e.to_string())?.set_ui_preferences(
        layout_mode,
        show_metadata,
        video_with_sound,
    )
}
