use super::blocking;
use crate::app_paths::CacheDir;
use crate::backups::overview::{self, Freed, Overview};
use crate::backups::recovery;
use crate::batch::desktop::JobGate;
use crate::capabilities::CapabilityStore;
use crate::preview::VideoPreviews;
use crate::state::{AppState, SharedState};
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
        Ok(overview::clear_cache(
            &app.state::<CacheDir>().0,
            &app.state::<VideoPreviews>(),
            &app.state::<CapabilityStore>(),
        ))
    })
    .await
}

/// For what deletes or moves files that a job could want: none starts, goes on
/// after a restart or is recorded meanwhile. Those that run have their
/// checkpoint on disk.
async fn between_jobs<R: Runtime, T: Send + 'static>(
    app: &AppHandle<R>,
    command: &'static str,
    work: impl FnOnce(&mut AppState) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    blocking(app, command, move |app| {
        let gate = app.state::<JobGate>();
        let _turn = gate.enter();
        let state = app.state::<SharedState>();
        let mut guard = state.lock().map_err(|error| error.to_string())?;
        work(&mut guard)
    })
    .await
}

/// Only those of `paths` that no history or job needs.
#[tauri::command]
pub async fn delete_orphan_backups<R: Runtime>(
    app: AppHandle<R>,
    paths: Vec<PathBuf>,
) -> Result<Freed, String> {
    between_jobs(&app, "delete_orphan_backups", move |state| {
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
    between_jobs(&app, "recover_originals", move |state| {
        recovery::give_back(state, &paths)
    })
    .await
}
