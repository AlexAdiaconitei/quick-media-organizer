// MSVC prints an informational line while creating the import library for the
// cdylib. It is not a problem in this crate and only adds noise to every build.
#![allow(unknown_lints)]
#![allow(linker_messages)]

mod batch;
mod commands;
mod error_log;
mod fs_util;
mod media;
mod metadata;
mod models;
mod path_util;
mod rename;
mod session;
mod state;
mod video;

use batch::{BatchRunner, SharedBatchState};
use error_log::{ErrorLog, SharedErrorLog};
use state::{AppState, SharedState};
use tauri::Manager;

#[cfg(desktop)]
fn updater_is_configured(config: Option<&serde_json::Value>) -> bool {
    config.is_some_and(|value| !value.is_null())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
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

            let app_data_dir = app
                .path()
                .app_data_dir()
                .expect("failed to resolve app data dir");
            let error_log = ErrorLog::new(app_data_dir.clone());
            app.manage(SharedErrorLog::new(error_log));
            app.manage(SharedState::new(AppState::new(app_data_dir)));
            app.manage(SharedBatchState::new(BatchRunner::new()));
            if let Err(error) = commands::batch::resume_interrupted_batch_job(app.handle()) {
                eprintln!("[QMO][batch] Could not restore batch checkpoint: {error}");
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // Workspace
            commands::workspace::pick_folder,
            commands::workspace::open_folder,
            commands::workspace::get_state,
            commands::workspace::dismiss_session_complete,
            commands::workspace::restart_queue,
            commands::workspace::set_options,
            commands::workspace::list_queue_items,
            // Organize
            commands::organize::rename_current,
            commands::organize::trash_current,
            commands::organize::move_current_to_folder,
            commands::organize::skip_current,
            commands::organize::undo_last,
            commands::organize::set_armed_folder,
            commands::organize::toggle_favorite_folder,
            // Video
            commands::video::resolve_video_preview,
            commands::video::diagnose_media_file,
            commands::video::trim_current_video,
            commands::video::probe_video_duration,
            // Batch
            commands::batch::describe_media_paths,
            commands::batch::pick_media_files,
            commands::batch::get_batch_presets,
            commands::batch::save_batch_preset,
            commands::batch::delete_batch_preset,
            commands::batch::get_last_batch_settings,
            commands::batch::estimate_batch_size,
            commands::batch::start_batch_job,
            commands::batch::cancel_batch_job,
            commands::batch::get_batch_job,
            commands::batch::finalize_batch_job,
            commands::batch::scan_folder_media,
            commands::batch::get_active_batch_job,
            // Settings
            commands::settings::get_app_settings,
            commands::settings::complete_first_run,
            commands::settings::set_locale,
            commands::settings::set_ui_preferences,
            // System
            commands::system::check_ffmpeg,
            commands::system::report_error,
            commands::system::get_error_log,
            commands::system::get_error_log_path,
            commands::system::clear_error_log,
            commands::system::get_ffmpeg_capabilities,
            commands::system::get_update_context,
        ])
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
