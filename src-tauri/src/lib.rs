// MSVC prints an informational line while creating the import library for the
// cdylib. It is not a problem in this crate and only adds noise to every build.
#![allow(unknown_lints)]
#![allow(linker_messages)]

mod app_paths;
#[cfg(test)]
mod armed_folder_tests;
mod batch;
mod capabilities;
mod child;
mod commands;
mod cut;
mod error_log;
mod file_locks;
mod fs_util;
#[cfg(test)]
mod ipc_tests;
#[cfg(test)]
mod job_tests;
mod media;
mod metadata;
mod models;
mod path_util;
mod rename;
mod session;
mod state;
mod trim;
mod video;

use batch::checkpoint::CheckpointStore;
use batch::desktop::{EncoderSource, JobGate, Sequence};
use batch::JobQueue;
use capabilities::{CapabilityStore, InstalledFfmpeg};
use commands::StateQueue;
use error_log::{ErrorLog, SharedErrorLog};
use state::{AppState, SharedState};
use std::path::PathBuf;
use tauri::{AppHandle, Manager, Runtime};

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
            $crate::commands::batch::cancel_batch_job,
            $crate::commands::batch::list_jobs,
            $crate::commands::batch::finalize_batch_job,
            $crate::commands::batch::scan_folder_media,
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
    encoder: EncoderSource,
) {
    let error_log = ErrorLog::new(&app_data_dir, app_paths::debug_log_dir());
    app.manage(SharedErrorLog::new(error_log));
    app.manage(CheckpointStore::new(&app_data_dir));
    let state = AppState::new(app_data_dir);
    app.manage(state.locks.clone());
    app.manage(SharedState::new(state));
    app.manage(StateQueue::default());
    app.manage(JobQueue::default());
    app.manage(Sequence::default());
    app.manage(JobGate::default());
    app.manage(capabilities);
    app.manage(encoder);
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
            let encoder = EncoderSource::installed(app.handle());
            manage_state(app.handle(), app_data_dir, capabilities, encoder);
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
