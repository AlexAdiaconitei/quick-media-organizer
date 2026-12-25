use super::{blocking, with_state};
use crate::app_paths::CacheDir;
use crate::backups::overview::{self, Freed, Overview};
use crate::backups::recovery;
use crate::state::SharedState;
use std::path::PathBuf;
use tauri::{AppHandle, Manager, Runtime};

#[tauri::command]
pub async fn get_storage_overview<R: Runtime>(app: AppHandle<R>) -> Result<Overview, String> {
    blocking(&app, "get_storage_overview", |app| {
        overview::read(&app.state::<SharedState>(), &app.state::<CacheDir>().0)
    })
    .await
}

/// Returns the bytes that were freed.
#[tauri::command]
pub async fn clear_cache<R: Runtime>(app: AppHandle<R>) -> Result<u64, String> {
    blocking(&app, "clear_cache", |app| {
        Ok(overview::clear_cache(&app.state::<CacheDir>().0))
    })
    .await
}

/// Only those of `paths` that no history needs. The state is locked meanwhile,
/// so that none can start needing them.
#[tauri::command]
pub async fn delete_orphan_backups<R: Runtime>(
    app: AppHandle<R>,
    paths: Vec<PathBuf>,
) -> Result<Freed, String> {
    with_state(&app, "delete_orphan_backups", move |state| {
        overview::delete_orphans(state, &paths)
    })
    .await
}

/// Gives their name back to originals that an interrupted operation left
/// without it. Returns how many; the queue may have changed.
#[tauri::command]
pub async fn recover_originals<R: Runtime>(
    app: AppHandle<R>,
    paths: Vec<PathBuf>,
) -> Result<usize, String> {
    with_state(&app, "recover_originals", move |state| {
        recovery::give_back(state, &paths)
    })
    .await
}
