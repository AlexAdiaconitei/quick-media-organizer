use super::with_state;
use crate::models::{AppSettings, LayoutMode};
use tauri::{AppHandle, Runtime};

#[tauri::command]
pub async fn get_app_settings<R: Runtime>(app: AppHandle<R>) -> Result<AppSettings, String> {
    with_state(&app, "get_app_settings", |state| {
        Ok(state.app_settings.clone())
    })
    .await
}

#[tauri::command]
pub async fn complete_first_run<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    with_state(&app, "complete_first_run", |state| {
        state.complete_first_run()
    })
    .await
}

#[tauri::command]
pub async fn set_locale<R: Runtime>(app: AppHandle<R>, locale: String) -> Result<(), String> {
    with_state(&app, "set_locale", |state| state.set_locale(locale)).await
}

#[tauri::command]
pub async fn set_ui_preferences<R: Runtime>(
    app: AppHandle<R>,
    layout_mode: LayoutMode,
    show_metadata: bool,
    video_with_sound: bool,
) -> Result<AppSettings, String> {
    with_state(&app, "set_ui_preferences", move |state| {
        state.set_ui_preferences(layout_mode, show_metadata, video_with_sound)
    })
    .await
}
