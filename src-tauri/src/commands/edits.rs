use super::blocking;
use crate::media::VIDEO_EXTENSIONS;
use crate::storage::{OpenedEdit, Storage, VideoEdit};
use std::path::Path;
use std::sync::Arc;
use tauri::{AppHandle, Manager, Runtime};

/// A video from anywhere, for the editor.
#[tauri::command]
pub async fn pick_video<R: Runtime>(app: AppHandle<R>) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;

    blocking(&app, "pick_video", |app| {
        let file = app
            .dialog()
            .file()
            .add_filter("Videos", VIDEO_EXTENSIONS)
            .blocking_pick_file();
        Ok(file.map(|path| path.to_string()))
    })
    .await
}

/// The cuts that were not exported, if any, and which version of the video is
/// there now.
#[tauri::command]
pub async fn open_video_edit<R: Runtime>(
    app: AppHandle<R>,
    path: String,
) -> Result<OpenedEdit, String> {
    blocking(&app, "open_video_edit", move |app| {
        app.state::<Arc<Storage>>().open_edit(Path::new(&path))
    })
    .await
}

/// Without `edit`, forgets the cuts. Wait for the answer before saving again:
/// two at once may finish in any order.
#[tauri::command]
pub async fn save_video_edit<R: Runtime>(
    app: AppHandle<R>,
    path: String,
    version: String,
    edit: Option<VideoEdit>,
) -> Result<(), String> {
    blocking(&app, "save_video_edit", move |app| {
        app.state::<Arc<Storage>>()
            .save_edit(Path::new(&path), &version, edit.as_ref())
    })
    .await
}
