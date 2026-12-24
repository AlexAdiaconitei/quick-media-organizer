use super::blocking;
use crate::details::MediaDetails;
use crate::thumbnails::{Failure, FullSizePhotos, ThumbnailRequest, Thumbnails};
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager, Runtime, State};

/// The files in sight, all of them. Answers at once; each thumbnail arrives in
/// a `thumbnail-ready` event.
#[tauri::command]
pub fn request_thumbnails(thumbnails: State<'_, Thumbnails>, wanted: Vec<ThumbnailRequest>) {
    thumbnails.request(wanted);
}

#[derive(Serialize)]
pub struct PhotoPreview {
    file: Option<PathBuf>,
    /// `unreadable`, `noFfmpeg`, or `cancelled` when another photo was asked
    /// for meanwhile.
    error: Option<&'static str>,
}

/// What to show for a photo: a JPEG copy when the webview cannot draw it.
#[tauri::command]
pub async fn resolve_photo_preview<R: Runtime>(
    app: AppHandle<R>,
    path: String,
) -> Result<PhotoPreview, String> {
    blocking(&app, "resolve_photo_preview", move |app| {
        let resolved = app.state::<FullSizePhotos>().resolve(Path::new(&path));
        if let Err(Failure::Unreadable(reason)) = &resolved {
            eprintln!("[QMO] {path} cannot be shown: {reason}");
        }
        Ok(PhotoPreview {
            error: resolved.as_ref().err().map(Failure::key),
            file: resolved.ok(),
        })
    })
    .await
}

/// Date, size and length of one file, for when the album has not been read yet.
#[tauri::command]
pub async fn get_media_details<R: Runtime>(
    app: AppHandle<R>,
    path: String,
) -> Result<MediaDetails, String> {
    blocking(&app, "get_media_details", move |_| {
        Ok(MediaDetails::read(Path::new(&path)))
    })
    .await
}
