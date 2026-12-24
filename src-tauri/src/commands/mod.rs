//! Tauri commands, grouped by the part of the app they serve.

pub mod batch;
pub mod organize;
pub mod settings;
pub mod system;
pub mod video;
pub mod workspace;

use crate::error_log::SharedErrorLog;
use serde_json::json;

fn log_rust_error(log: &SharedErrorLog, command: &str, error: &str) {
    if let Ok(guard) = log.lock() {
        let _ = guard.report(
            "rust",
            "error",
            error,
            Some(json!({ "command": command })),
            None,
        );
    }
}

fn wrap<T>(log: &SharedErrorLog, command: &str, result: Result<T, String>) -> Result<T, String> {
    if let Err(ref error) = result {
        log_rust_error(log, command, error);
    }
    result
}
