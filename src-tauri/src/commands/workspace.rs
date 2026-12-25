use super::{blocking, log_notice, with_state};
use crate::batch::desktop::{self, JobGate};
use crate::models::{AppSettings, FrontendState, MediaItem, QueueItems, RenameMode, SortMode};
use crate::shutdown::Closing;
use crate::state::SharedState;
use crate::storage::{Folder, Notice, Storage, WorkspaceId};
use crate::workspaces::{self, Availability, Request, WorkspaceInfo};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, Manager, Runtime};

#[tauri::command]
pub async fn pick_folder<R: Runtime>(app: AppHandle<R>) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;

    blocking(&app, "pick_folder", |app| {
        let folder = app.dialog().file().blocking_pick_folder();
        Ok(folder.map(|path| path.to_string()))
    })
    .await
}

#[tauri::command]
pub async fn open_folder<R: Runtime>(
    app: AppHandle<R>,
    path: String,
) -> Result<FrontendState, String> {
    open(&app, "open_folder", Request::Path(PathBuf::from(path))).await
}

/// The state is locked by [`workspaces::open`] itself, only while it needs it:
/// reading the folder can take long, and the rest of the app goes on.
async fn open<R: Runtime>(
    app: &AppHandle<R>,
    command: &'static str,
    request: Request,
) -> Result<FrontendState, String> {
    blocking(app, command, move |app| {
        // Until the interrupted jobs are back, nobody knows which files they
        // use.
        drop(app.state::<JobGate>().enter());
        let state = app.state::<SharedState>();
        workspaces::open(&state, &request)?;
        let mut state = state.lock().map_err(|error| error.to_string())?;
        let (session_reset, resume_from, subfolder_media_count) =
            state.take_transient_open_notices();
        let mut frontend = state.to_frontend_state();
        frontend.session_reset = session_reset;
        frontend.resume_from = resume_from;
        frontend.subfolder_media_count = subfolder_media_count;
        Ok(frontend)
    })
    .await
}

/// Everything the first screen needs, without looking at any album.
#[derive(Serialize)]
pub struct Bootstrap {
    pub settings: AppSettings,
    pub state: FrontendState,
    /// `availability` is still unknown: `list_workspaces` finds out.
    pub workspaces: Vec<WorkspaceInfo>,
    /// What went wrong while loading. From here on, notices arrive through
    /// the `storage-notice` event, so listen to it before asking. Same for
    /// `window-closing`, see [`Closing`].
    pub notices: Vec<Notice>,
}

#[tauri::command]
pub async fn get_bootstrap<R: Runtime>(app: AppHandle<R>) -> Result<Bootstrap, String> {
    app.state::<Closing>().window_is_up();
    let log = app.clone();
    with_state(&app, "get_bootstrap", move |state| {
        // An unusable registry has its own notice and must not stop the start.
        let workspaces = workspaces::list_unchecked(&state.storage).unwrap_or_default();
        let notices = state.storage.notices.take();
        for notice in &notices {
            log_notice(&log, notice);
        }
        // The event was for a page that is gone, if this one was reloaded.
        state.settle_queue();
        Ok(Bootstrap {
            settings: state.app_settings.clone(),
            state: state.to_frontend_state(),
            workspaces,
            notices,
        })
    })
    .await
}

#[tauri::command]
pub async fn list_workspaces<R: Runtime>(app: AppHandle<R>) -> Result<Vec<WorkspaceInfo>, String> {
    blocking(&app, "list_workspaces", |app| {
        workspaces::list(&app.state::<Arc<Storage>>())
    })
    .await
}

#[tauri::command]
pub async fn get_workspace_cover<R: Runtime>(
    app: AppHandle<R>,
    id: WorkspaceId,
) -> Result<Option<MediaItem>, String> {
    blocking(&app, "get_workspace_cover", move |app| {
        workspaces::cover(&app.state::<Arc<Storage>>(), &id)
    })
    .await
}

#[tauri::command]
pub async fn open_workspace<R: Runtime>(
    app: AppHandle<R>,
    id: WorkspaceId,
) -> Result<FrontendState, String> {
    open(&app, "open_workspace", Request::Known(id)).await
}

/// Puts a folder on the list without opening it.
#[tauri::command]
pub async fn add_workspace<R: Runtime>(
    app: AppHandle<R>,
    path: String,
) -> Result<WorkspaceInfo, String> {
    blocking(&app, "add_workspace", move |app| {
        let folder = Folder::probe(Path::new(&path))?;
        let workspace = app.state::<Arc<Storage>>().add_workspace(&folder)?;
        Ok(WorkspaceInfo::new(workspace, Availability::Available))
    })
    .await
}

/// Leaves out what is not to be changed. An empty name goes back to the
/// folder's own.
#[tauri::command]
pub async fn update_workspace<R: Runtime>(
    app: AppHandle<R>,
    id: WorkspaceId,
    name: Option<String>,
    pinned: Option<bool>,
) -> Result<WorkspaceInfo, String> {
    blocking(&app, "update_workspace", move |app| {
        let workspace = app
            .state::<Arc<Storage>>()
            .change_workspace(&id, |workspace| {
                if let Some(name) = name {
                    workspace.rename(&name);
                }
                workspace.pinned = pinned.unwrap_or(workspace.pinned);
            })?;
        Ok(WorkspaceInfo::new(workspace, Availability::Unknown))
    })
    .await
}

/// Forgets the workspace and its history. The files stay where they are.
/// `storage.unusedSession` means that it needs `confirmed`.
#[tauri::command]
pub async fn remove_workspace<R: Runtime>(
    app: AppHandle<R>,
    id: WorkspaceId,
    confirmed: Option<bool>,
) -> Result<FrontendState, String> {
    blocking(&app, "remove_workspace", move |app| {
        desktop::without_jobs(app, &id, || {
            let state = app.state::<SharedState>();
            let mut state = state.lock().map_err(|error| error.to_string())?;
            state.remove_workspace(&id, confirmed.unwrap_or(false))?;
            Ok(state.to_frontend_state())
        })
    })
    .await
}

/// For an album that was moved. If it is the open one, ask for `get_state`.
/// `storage.differentAlbum` means that it needs `confirmed`.
#[tauri::command]
pub async fn relocate_workspace<R: Runtime>(
    app: AppHandle<R>,
    id: WorkspaceId,
    path: String,
    confirmed: Option<bool>,
) -> Result<WorkspaceInfo, String> {
    blocking(&app, "relocate_workspace", move |app| {
        let workspace = desktop::without_jobs(app, &id, || {
            workspaces::relocate(
                &app.state::<SharedState>(),
                &id,
                Path::new(&path),
                confirmed.unwrap_or(false),
            )
        })?;
        Ok(WorkspaceInfo::new(workspace, Availability::Available))
    })
    .await
}

#[tauri::command]
pub async fn close_workspace<R: Runtime>(app: AppHandle<R>) -> Result<FrontendState, String> {
    with_state(&app, "close_workspace", |state| {
        state.close_workspace()?;
        Ok(state.to_frontend_state())
    })
    .await
}

#[tauri::command]
pub async fn get_state<R: Runtime>(app: AppHandle<R>) -> Result<FrontendState, String> {
    with_state(&app, "get_state", |state| Ok(state.to_frontend_state())).await
}

/// After `queue-dates-ready`. The current file is the same afterwards, in what
/// can be another position.
#[tauri::command]
pub async fn settle_queue<R: Runtime>(app: AppHandle<R>) -> Result<FrontendState, String> {
    with_state(&app, "settle_queue", |state| {
        state.settle_queue();
        Ok(state.to_frontend_state())
    })
    .await
}

#[tauri::command]
pub async fn dismiss_session_complete<R: Runtime>(
    app: AppHandle<R>,
) -> Result<FrontendState, String> {
    with_state(&app, "dismiss_session_complete", |state| {
        state.dismiss_session_complete()?;
        Ok(state.to_frontend_state())
    })
    .await
}

#[tauri::command]
pub async fn restart_queue<R: Runtime>(app: AppHandle<R>) -> Result<FrontendState, String> {
    with_state(&app, "restart_queue", |state| {
        state.restart_queue()?;
        Ok(state.to_frontend_state())
    })
    .await
}

#[tauri::command]
pub async fn set_options<R: Runtime>(
    app: AppHandle<R>,
    sort_mode: SortMode,
    scan_recursive: bool,
    rename_mode: RenameMode,
) -> Result<FrontendState, String> {
    with_state(&app, "set_options", move |state| {
        state.set_options(sort_mode, scan_recursive, rename_mode)?;
        Ok(state.to_frontend_state())
    })
    .await
}

#[tauri::command]
pub async fn list_queue_items<R: Runtime>(app: AppHandle<R>) -> Result<QueueItems, String> {
    with_state(&app, "list_queue_items", |state| Ok(state.list_items())).await
}
