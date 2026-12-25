//! Previews of the running app: events to its window, and the encoders found
//! in this computer.

use super::{PreviewEvent, PreviewUpdate, VideoPreviews};
use crate::capabilities::CapabilityStore;
use serde::Serialize;
use std::path::Path;
use tauri::{AppHandle, Emitter, Manager, Runtime};

const UPDATE_EVENT: &str = "video-preview";
const STRIP_EVENT: &str = "video-strip";

#[derive(Clone, Serialize)]
struct UpdatePayload<'a> {
    id: &'a str,
    #[serde(flatten)]
    update: PreviewUpdate,
}

#[derive(Clone, Serialize)]
struct StripPayload<'a> {
    id: &'a str,
    index: usize,
    file: String,
}

pub fn connect<R: Runtime>(app: &AppHandle<R>, cache_dir: &Path, limit_gb: u32) -> VideoPreviews {
    let (store, window) = (app.clone(), app.clone());
    VideoPreviews::new(
        cache_dir,
        limit_gb,
        move || {
            let capabilities = store.state::<CapabilityStore>().get();
            capabilities.map_or_else(|_| Vec::new(), |found| found.video_backends)
        },
        move |id, event| {
            let _ = match event {
                PreviewEvent::Update(update) => {
                    window.emit(UPDATE_EVENT, UpdatePayload { id, update })
                }
                PreviewEvent::Strip { index, file } => {
                    window.emit(STRIP_EVENT, StripPayload { id, index, file })
                }
            };
        },
    )
}
