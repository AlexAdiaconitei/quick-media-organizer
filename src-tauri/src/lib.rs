// MSVC prints an informational line while creating the import library for the
// cdylib. It is not a problem in this crate and only adds noise to every build.
#![allow(unknown_lints)]
#![allow(linker_messages)]

mod app_paths;
#[cfg(test)]
mod armed_folder_tests;
mod batch;
mod capabilities;
mod commands;
mod cut;
// The opening of an album does not use most of it yet.
#[expect(dead_code)]
mod details;
mod error_log;
mod fs_util;
#[cfg(test)]
mod ipc_tests;
mod media;
mod metadata;
mod models;
mod path_util;
// The opening of an album does not use it yet.
#[cfg_attr(not(test), expect(dead_code))]
mod queue_order;
mod rename;
mod session;
mod state;
mod thumbnails;
mod trim;
mod video;

use batch::desktop::JobGate;
use batch::{BatchRunner, SharedBatchState};
use capabilities::{CapabilityStore, InstalledFfmpeg};
use commands::StateQueue;
use error_log::{ErrorLog, SharedErrorLog};
use state::{AppState, SharedState};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter, Manager, Runtime};
use thumbnails::{FullSizePhotos, Thumbnails};

/// Every command the window can call. A macro so the tests drive the same list
/// on the mock runtime.
macro_rules! command_handler {
    () => {
        tauri::generate_handler![
            // Workspace
            $crate::commands::workspace::pick_folder,
            $crate::commands::workspace::open_folder,
            $crate::commands::workspace::get_state,
            $crate::commands::workspace::dismiss_session_complete,
            $crate::commands::workspace::restart_queue,
            $crate::commands::workspace::set_options,
            $crate::commands::workspace::list_queue_items,
            // Organize
            $crate::commands::organize::rename_current,
            $crate::commands::organize::trash_current,
            $crate::commands::organize::move_current_to_folder,
            $crate::commands::organize::skip_current,
            $crate::commands::organize::undo_last,
            $crate::commands::organize::set_armed_folder,
            $crate::commands::organize::toggle_favorite_folder,
            // Video
            $crate::commands::video::resolve_video_preview,
            $crate::commands::video::diagnose_media_file,
            $crate::commands::video::trim_current_video,
            $crate::commands::video::probe_video_duration,
            $crate::commands::video::probe_media,
            $crate::commands::video::keyframe_before,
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
            $crate::commands::batch::cancel_batch_job,
            $crate::commands::batch::get_batch_job,
            $crate::commands::batch::finalize_batch_job,
            $crate::commands::batch::scan_folder_media,
            $crate::commands::batch::get_active_batch_job,
            // Settings
            $crate::commands::settings::get_app_settings,
            $crate::commands::settings::complete_first_run,
            $crate::commands::settings::set_locale,
            $crate::commands::settings::set_ui_preferences,
            // System
            $crate::commands::system::check_ffmpeg,
            $crate::commands::system::report_error,
            $crate::commands::system::get_error_log,
            $crate::commands::system::get_error_log_path,
            $crate::commands::system::clear_error_log,
            $crate::commands::system::get_ffmpeg_capabilities,
            $crate::commands::system::redetect_ffmpeg_capabilities,
            $crate::commands::system::get_update_context,
        ]
    };
}
#[cfg(test)]
use command_handler;

/// Everything the commands expect to find. Nothing here starts a process.
fn manage_state<R: Runtime>(
    app: &AppHandle<R>,
    app_data_dir: PathBuf,
    capabilities: CapabilityStore,
) {
    let error_log = ErrorLog::new(&app_data_dir, app_paths::debug_log_dir());
    app.manage(SharedErrorLog::new(error_log));
    app.manage(SharedState::new(AppState::new(app_data_dir)));
    app.manage(StateQueue::default());
    app.manage(SharedBatchState::new(BatchRunner::new()));
    app.manage(JobGate::default());
    app.manage(capabilities);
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
            manage_state(app.handle(), app_data_dir, capabilities);
            manage_thumbnails(app.handle(), &app_paths::cache_dir(app)?);
            batch::desktop::resume_in_background(app.handle());
            Ok(())
        })
        .invoke_handler(command_handler!())
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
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
