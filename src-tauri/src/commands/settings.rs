use super::with_state;
use crate::models::{AppSettings, LayoutMode};
use crate::preview::VideoPreviews;
use tauri::{AppHandle, Manager, Runtime};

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
    show_shortcuts: bool,
) -> Result<AppSettings, String> {
    with_state(&app, "set_ui_preferences", move |state| {
        state.set_ui_preferences(layout_mode, show_metadata, video_with_sound, show_shortcuts)
    })
    .await
}

/// Room for video previews. What no longer fits is deleted at once.
#[tauri::command]
pub async fn set_preview_cache_limit<R: Runtime>(
    app: AppHandle<R>,
    gigabytes: u32,
) -> Result<(), String> {
    with_state(&app, "set_preview_cache_limit", move |state| {
        state.set_preview_cache_limit(gigabytes)
    })
    .await?;
    super::blocking(&app, "set_preview_cache_limit", move |app| {
        app.state::<VideoPreviews>().set_limit(gigabytes);
        Ok(())
    })
    .await
}
