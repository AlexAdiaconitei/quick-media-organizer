use super::with_state;
use crate::block::Step;
use crate::models::{ActionResult, FrontendState};
use crate::state::block::{BlockPreview, BlockRequest};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, Runtime};

const BLOCK_PROGRESS_EVENT: &str = "block-progress";
/// As often as a bar that moves needs it.
const BLOCK_PROGRESS_EVERY: Duration = Duration::from_millis(50);

/// Stops the block that is moving files, which goes back.
#[derive(Default)]
pub struct BlockCancel(AtomicBool);

#[derive(Clone, Serialize)]
struct BlockProgress {
    done: usize,
    total: usize,
    part: f64,
}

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
    let watch = watch_block(&app);
    with_state(&app, "undo_last", move |state| {
        state.undo_last_watched(&watch)
    })
    .await
}

/// What a block would do, with the files that jobs are using.
#[tauri::command]
pub async fn preview_block<R: Runtime>(
    app: AppHandle<R>,
    request: BlockRequest,
) -> Result<BlockPreview, String> {
    with_state(&app, "preview_block", move |state| {
        state.preview_block(&request)
    })
    .await
}

/// Renames, deletes or moves many files, or none. `signature` comes from the
/// preview that the user accepted: with another one now, nothing is done.
#[tauri::command]
pub async fn run_block<R: Runtime>(
    app: AppHandle<R>,
    request: BlockRequest,
    signature: Option<String>,
) -> Result<ActionResult, String> {
    let watch = watch_block(&app);
    with_state(&app, "run_block", move |state| {
        state.run_block(&request, signature.as_deref(), &watch)
    })
    .await
}

/// Also for an undo. Without anything running it does nothing.
#[tauri::command]
pub async fn cancel_block<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    app.state::<BlockCancel>().0.store(true, Ordering::SeqCst);
    Ok(())
}

fn watch_block<R: Runtime>(app: &AppHandle<R>) -> impl Fn(Step) -> bool + Send + 'static {
    app.state::<BlockCancel>().0.store(false, Ordering::SeqCst);
    let app = app.clone();
    let told = Mutex::new(None::<Instant>);
    move |Step { done, total, part }| {
        if let Ok(mut told) = told.lock() {
            if done == total || told.is_none_or(|at| at.elapsed() >= BLOCK_PROGRESS_EVERY) {
                *told = Some(Instant::now());
                let _ = app.emit(BLOCK_PROGRESS_EVENT, BlockProgress { done, total, part });
            }
        }
        !app.state::<BlockCancel>().0.load(Ordering::SeqCst)
    }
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
