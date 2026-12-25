use super::{blocking, with_state};
use crate::batch::desktop::JobGate;
use crate::models::{FrontendState, MediaItem, RenameMode, SortMode};
use std::path::PathBuf;
use tauri::{AppHandle, Manager, Runtime};

#[tauri::command]
pub async fn pick_folder<R: Runtime>(app: AppHandle<R>) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;

    blocking(&app, "pick_folder", |app| {
        let folder = app.dialog().file().blocking_pick_folder();
        Ok(folder.map(|path| path.to_string()))
    })
    .await
}

#[tauri::command]
pub async fn open_folder<R: Runtime>(
    app: AppHandle<R>,
    path: String,
) -> Result<FrontendState, String> {
    // Until the interrupted jobs are back, nobody knows which files they use.
    blocking(&app, "open_folder", |app| {
        drop(app.state::<JobGate>().enter());
        Ok(())
    })
    .await?;
    with_state(&app, "open_folder", move |state| {
        state.open_folder(PathBuf::from(path))?;
        let (session_reset, resume_from, subfolder_media_count) =
            state.take_transient_open_notices();
        let mut frontend = state.to_frontend_state();
        frontend.session_reset = session_reset;
        frontend.resume_from = resume_from;
        frontend.subfolder_media_count = subfolder_media_count;
        Ok(frontend)
    })
    .await
}

#[tauri::command]
pub async fn get_state<R: Runtime>(app: AppHandle<R>) -> Result<FrontendState, String> {
    with_state(&app, "get_state", |state| Ok(state.to_frontend_state())).await
}

#[tauri::command]
pub async fn dismiss_session_complete<R: Runtime>(
    app: AppHandle<R>,
) -> Result<FrontendState, String> {
    with_state(&app, "dismiss_session_complete", |state| {
        state.dismiss_session_complete()?;
        Ok(state.to_frontend_state())
    })
    .await
}

#[tauri::command]
pub async fn restart_queue<R: Runtime>(app: AppHandle<R>) -> Result<FrontendState, String> {
    with_state(&app, "restart_queue", |state| {
        state.restart_queue()?;
        Ok(state.to_frontend_state())
    })
    .await
}

#[tauri::command]
pub async fn set_options<R: Runtime>(
    app: AppHandle<R>,
    sort_mode: SortMode,
    scan_recursive: bool,
    rename_mode: RenameMode,
) -> Result<FrontendState, String> {
    with_state(&app, "set_options", move |state| {
        state.set_options(sort_mode, scan_recursive, rename_mode)?;
        Ok(state.to_frontend_state())
    })
    .await
}

#[tauri::command]
pub async fn list_queue_items<R: Runtime>(app: AppHandle<R>) -> Result<Vec<MediaItem>, String> {
    with_state(&app, "list_queue_items", |state| Ok(state.list_items())).await
}
