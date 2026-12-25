// MSVC prints an informational line while creating the import library for the
// cdylib. It is not a problem in this crate and only adds noise to every build.
#![allow(unknown_lints)]
#![allow(linker_messages)]

mod app_paths;
#[cfg(test)]
mod armed_folder_tests;
mod backups;
mod batch;
mod block;
#[cfg(test)]
mod block_tests;
mod capabilities;
mod child;
mod commands;
mod cut;
#[cfg(test)]
mod data_loss_tests;
mod details;
mod encoder_gate;
mod error_log;
mod file_locks;
mod fs_util;
mod instance;
#[cfg(test)]
mod ipc_tests;
#[cfg(test)]
mod job_tests;
mod media;
mod metadata;
mod models;
#[cfg(test)]
mod opening_tests;
mod path_util;
mod preview;
mod queue_order;
mod readers;
mod rename;
mod shutdown;
mod state;
mod storage;
mod thumbnails;
mod trim;
mod undo;
mod video;
#[cfg(test)]
mod workspace_tests;
mod workspaces;

use batch::checkpoint::CheckpointStore;
use batch::desktop::{EncoderSource, JobGate, Sequence};
use batch::JobQueue;
use capabilities::{CapabilityStore, InstalledFfmpeg};
use commands::organize::BlockCancel;
use commands::StateQueue;
use details::AlbumDetails;
use error_log::{ErrorLog, SharedErrorLog};
use shutdown::Closing;
use state::{AppState, SharedState};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use storage::Storage;
use tauri::{AppHandle, Emitter, Manager, RunEvent, Runtime, WindowEvent};
use thumbnails::{FullSizePhotos, Thumbnails};

/// Carries a `storage::Notice` to the window.
const STORAGE_NOTICE_EVENT: &str = "storage-notice";
/// The dates of the open album are known: `settle_queue` puts them to use.
const QUEUE_DATES_EVENT: &str = "queue-dates-ready";

/// Every command the window can call. A macro so the tests drive the same list
/// on the mock runtime.
macro_rules! command_handler {
    () => {
        tauri::generate_handler![
            // Workspace
            $crate::commands::workspace::pick_folder,
            $crate::commands::workspace::open_folder,
            $crate::commands::workspace::get_bootstrap,
            $crate::commands::workspace::list_workspaces,
            $crate::commands::workspace::get_workspace_cover,
            $crate::commands::workspace::open_workspace,
            $crate::commands::workspace::add_workspace,
            $crate::commands::workspace::update_workspace,
            $crate::commands::workspace::remove_workspace,
            $crate::commands::workspace::relocate_workspace,
            $crate::commands::workspace::close_workspace,
            $crate::commands::workspace::get_state,
            $crate::commands::workspace::settle_queue,
            $crate::commands::workspace::dismiss_session_complete,
            $crate::commands::workspace::restart_queue,
            $crate::commands::workspace::set_options,
            $crate::commands::workspace::list_queue_items,
            // Organize
            $crate::commands::organize::rename_current,
            $crate::commands::organize::trash_current,
            $crate::commands::organize::move_current_to_folder,
            $crate::commands::organize::skip_current,
            $crate::commands::organize::go_to_file,
            $crate::commands::organize::undo_last,
            $crate::commands::organize::preview_block,
            $crate::commands::organize::run_block,
            $crate::commands::organize::cancel_block,
            $crate::commands::organize::set_armed_folder,
            $crate::commands::organize::toggle_favorite_folder,
            // Video
            $crate::commands::video::resolve_video_preview,
            $crate::commands::video::fall_back_video_preview,
            $crate::commands::video::focus_video_preview,
            $crate::commands::video::cancel_video_preview,
            $crate::commands::video::close_video_preview,
            $crate::commands::video::request_filmstrip,
            $crate::commands::video::get_waveform,
            $crate::commands::video::diagnose_media_file,
            $crate::commands::video::trim_current_video,
            $crate::commands::video::probe_video_duration,
            $crate::commands::video::probe_media,
            $crate::commands::video::keyframe_before,
            // Editor
            $crate::commands::edits::pick_video,
            $crate::commands::edits::open_video_edit,
            $crate::commands::edits::save_video_edit,
            // Thumbnails
            $crate::commands::thumbnails::request_thumbnails,
            $crate::commands::thumbnails::resolve_photo_preview,
            $crate::commands::thumbnails::get_media_details,
            // Batch
            $crate::commands::batch::describe_media_paths,
            $crate::commands::batch::pick_media_files,
            $crate::commands::batch::get_batch_presets,
            $crate::commands::batch::save_batch_preset,
            $crate::commands::batch::delete_batch_preset,
            $crate::commands::batch::get_last_batch_settings,
            $crate::commands::batch::estimate_batch_size,
            $crate::commands::batch::start_batch_job,
            $crate::commands::batch::start_cut_job,
            $crate::commands::batch::check_cut_names,
            $crate::commands::batch::get_backup_folders,
            $crate::commands::batch::cancel_batch_job,
            $crate::commands::batch::retry_batch_job,
            $crate::commands::batch::list_jobs,
            $crate::commands::batch::finalize_batch_job,
            $crate::commands::batch::scan_folder_media,
            // Settings
            $crate::commands::settings::get_app_settings,
            $crate::commands::settings::complete_first_run,
            $crate::commands::settings::set_locale,
            $crate::commands::settings::set_ui_preferences,
            $crate::commands::settings::set_preview_cache_limit,
            // Storage
            $crate::commands::storage::get_storage_overview,
            $crate::commands::storage::clear_cache,
            $crate::commands::storage::delete_orphan_backups,
            $crate::commands::storage::recover_originals,
            // System
            $crate::commands::system::check_ffmpeg,
            $crate::commands::system::report_error,
            $crate::commands::system::get_error_log,
            $crate::commands::system::get_error_log_path,
            $crate::commands::system::clear_error_log,
            $crate::commands::system::get_ffmpeg_capabilities,
            $crate::commands::system::redetect_ffmpeg_capabilities,
            $crate::commands::system::get_update_context,
            $crate::commands::system::confirm_closing,
        ]
    };
}
#[cfg(test)]
use command_handler;

/// Everything the commands expect to find. Nothing here starts a process.
fn manage_state<R: Runtime>(
    app: &AppHandle<R>,
    app_data_dir: PathBuf,
    cache_dir: PathBuf,
    capabilities: CapabilityStore,
    encoder: EncoderSource,
) {
    let error_log = ErrorLog::new(&app_data_dir, app_paths::debug_log_dir());
    app.manage(SharedErrorLog::new(error_log));
    app.manage(CheckpointStore::new(&app_data_dir));
    let window = app.clone();
    let details = AlbumDetails::new(&cache_dir, move || {
        let _ = window.emit(QUEUE_DATES_EVENT, ());
    });
    let state = AppState::with_details(app_data_dir, details);
    let window = app.clone();
    state.storage.notices.connect(move |notice| {
        commands::log_notice(&window, notice);
        let _ = window.emit(STORAGE_NOTICE_EVENT, notice);
    });
    app.manage(Arc::clone(&state.storage));
    app.manage(state.locks.clone());
    app.manage(preview::desktop::connect(
        app,
        &cache_dir,
        state.app_settings.preview_cache_gb,
    ));
    app.manage(app_paths::CacheDir(cache_dir));
    app.manage(SharedState::new(state));
    app.manage(Closing::default());
    app.manage(StateQueue::default());
    app.manage(BlockCancel::default());
    app.manage(JobQueue::default());
    app.manage(Sequence::default());
    app.manage(JobGate::default());
    app.manage(capabilities);
    app.manage(encoder);
}

fn manage_thumbnails<R: Runtime>(app: &AppHandle<R>, cache_dir: &Path) {
    let window = app.clone();
    app.manage(Thumbnails::new(cache_dir, move |result| {
        let _ = window.emit(thumbnails::READY_EVENT, result);
    }));
    app.manage(FullSizePhotos::new(cache_dir));
}

#[cfg(desktop)]
fn updater_is_configured(config: Option<&serde_json::Value>) -> bool {
    config.is_some_and(|value| !value.is_null())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    app_paths::isolate_webview().expect("failed to isolate the webview profile");
    let context = tauri::generate_context!();

    // Before anything is read. It is held until the process ends.
    #[cfg(desktop)]
    let _lock = {
        let data_dir = app_paths::data_dir_for(&context.config().identifier)
            .expect("failed to find the data folder");
        match instance::claim(&data_dir, instance::RESTART_WAIT) {
            Ok(lock) => Some(lock),
            Err(instance::Refusal::InUse) => {
                instance::tell_it_is_already_open(storage::saved_locale(&data_dir).as_deref());
                return;
            }
            // Refusing to start would not make the data any safer.
            Err(instance::Refusal::Unknown(error)) => {
                eprintln!("[QMO] Could not lock the data folder: {error}");
                None
            }
        }
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            #[cfg(desktop)]
            if updater_is_configured(app.config().plugins.0.get("updater")) {
                app.handle()
                    .plugin(tauri_plugin_updater::Builder::new().build())?;
            }

            let app_data_dir = app_paths::data_dir(app)?;
            let capabilities = CapabilityStore::new(
                capabilities::capabilities_file(app.handle())?,
                Box::new(InstalledFfmpeg),
            );
            let cache_dir = app_paths::cache_dir(app)?;
            let old_previews = app_data_dir.clone();
            std::thread::spawn(move || app_paths::delete_old_previews(&old_previews));
            manage_thumbnails(app.handle(), &cache_dir);
            let encoder = EncoderSource::installed(app.handle());
            manage_state(app.handle(), app_data_dir, cache_dir, capabilities, encoder);
            batch::desktop::resume_in_background(app.handle());
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                shutdown::on_close_requested(window, api);
            }
        })
        .invoke_handler(command_handler!())
        .build(context)
        .expect("error while building tauri application")
        .run(|app, event| {
            // Ways out that never ask the window, like Cmd+Q or a restart.
            if let RunEvent::Exit = event {
                app.state::<preview::VideoPreviews>().close_all();
                let _ = app.state::<Arc<Storage>>().flush();
            }
        });
}

#[cfg(all(test, desktop))]
mod tests {
    use super::updater_is_configured;

    #[test]
    fn updater_is_not_started_without_configuration() {
        assert!(!updater_is_configured(None));
        assert!(!updater_is_configured(Some(&serde_json::Value::Null)));
    }

    #[test]
    fn updater_is_started_when_configuration_exists() {
        let config = serde_json::json!({
            "pubkey": "test-key",
            "endpoints": ["https://example.com/latest.json"]
        });

        assert!(updater_is_configured(Some(&config)));
    }
}
