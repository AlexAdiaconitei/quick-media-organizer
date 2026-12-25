use super::with_state;
use crate::models::{ActionResult, FrontendState};
use tauri::{AppHandle, Runtime};

#[tauri::command]
pub async fn rename_current<R: Runtime>(
    app: AppHandle<R>,
    name: String,
) -> Result<ActionResult, String> {
    with_state(&app, "rename_current", move |state| {
        state.rename_current(&name)
    })
    .await
}

#[tauri::command]
pub async fn trash_current<R: Runtime>(app: AppHandle<R>) -> Result<ActionResult, String> {
    with_state(&app, "trash_current", |state| state.trash_current()).await
}

#[tauri::command]
pub async fn move_current_to_folder<R: Runtime>(
    app: AppHandle<R>,
    folder: String,
    name: Option<String>,
) -> Result<ActionResult, String> {
    with_state(&app, "move_current_to_folder", move |state| {
        state.move_current_to_folder(Some(folder), name)
    })
    .await
}

#[tauri::command]
pub async fn skip_current<R: Runtime>(
    app: AppHandle<R>,
    delta: i32,
) -> Result<FrontendState, String> {
    with_state(&app, "skip_current", move |state| {
        state.skip(delta)?;
        Ok(state.to_frontend_state())
    })
    .await
}

/// `action.fileGone` if the file is not in the queue any more.
#[tauri::command]
pub async fn go_to_file<R: Runtime>(
    app: AppHandle<R>,
    path: String,
) -> Result<FrontendState, String> {
    with_state(&app, "go_to_file", move |state| {
        if !state.go_to(&path) {
            return Err("action.fileGone".into());
        }
        Ok(state.to_frontend_state())
    })
    .await
}

#[tauri::command]
pub async fn undo_last<R: Runtime>(app: AppHandle<R>) -> Result<ActionResult, String> {
    with_state(&app, "undo_last", |state| state.undo_last()).await
}

#[tauri::command]
pub async fn set_armed_folder<R: Runtime>(
    app: AppHandle<R>,
    folder: Option<String>,
) -> Result<FrontendState, String> {
    with_state(&app, "set_armed_folder", move |state| {
        state.set_armed_folder(folder)?;
        Ok(state.to_frontend_state())
    })
    .await
}

#[tauri::command]
pub async fn toggle_favorite_folder<R: Runtime>(
    app: AppHandle<R>,
    folder: String,
) -> Result<FrontendState, String> {
    with_state(&app, "toggle_favorite_folder", move |state| {
        state.toggle_favorite(&folder)?;
        Ok(state.to_frontend_state())
    })
    .await
}
