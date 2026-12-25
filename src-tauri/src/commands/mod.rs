//! Tauri commands, grouped by the part of the app they serve.
//!
//! Tauri runs plain `fn` commands on the main thread, where anything slow
//! freezes the window. Every command that touches the disk, starts a process
//! or needs a mutex that can be held meanwhile goes through [`blocking`] or
//! [`with_state`] instead.

pub mod batch;
pub mod edits;
pub mod organize;
pub mod settings;
pub mod storage;
pub mod system;
pub mod thumbnails;
pub mod video;
pub mod workspace;

use crate::error_log::SharedErrorLog;
use crate::state::{AppState, SharedState};
use crate::storage::Notice;
use serde_json::json;
use tauri::{AppHandle, Manager, Runtime};

/// Hands out turns on the app state in the order they were asked for. The
/// state's own mutex makes no such promise, and two quick changes to the same
/// preference must not be applied backwards.
#[derive(Default)]
pub struct StateQueue(tauri::async_runtime::Mutex<()>);

fn log_rust_error<R: Runtime>(app: &AppHandle<R>, command: &str, error: &str) {
    if let Ok(guard) = app.state::<SharedErrorLog>().lock() {
        let _ = guard.report(
            "rust",
            "error",
            error,
            Some(json!({ "command": command })),
            None,
        );
    }
}

/// What the user was told outside of any command.
pub fn log_notice<R: Runtime>(app: &AppHandle<R>, notice: &Notice) {
    if let Ok(guard) = app.state::<SharedErrorLog>().lock() {
        let _ = guard.report(
            "rust",
            "warning",
            &notice.key,
            Some(json!(notice.args)),
            None,
        );
    }
}

/// Runs `work` on a worker thread and records its error in the log.
async fn blocking<R: Runtime, T: Send + 'static>(
    app: &AppHandle<R>,
    command: &'static str,
    work: impl FnOnce(&AppHandle<R>) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let result = work(&app);
        if let Err(error) = &result {
            log_rust_error(&app, command, error);
        }
        result
    })
    .await
    .map_err(|error| format!("{command} stopped unexpectedly: {error}"))?
}

/// [`blocking`] with exclusive access to the app state. Not for ffmpeg: every
/// other command waits until `work` returns.
async fn with_state<R: Runtime, T: Send + 'static>(
    app: &AppHandle<R>,
    command: &'static str,
    work: impl FnOnce(&mut AppState) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let queue = app.state::<StateQueue>();
    let _turn = queue.0.lock().await;
    blocking(app, command, move |app| {
        let state = app.state::<SharedState>();
        let mut guard = state.lock().map_err(|error| error.to_string())?;
        work(&mut guard)
    })
    .await
}
