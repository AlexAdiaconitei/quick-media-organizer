use super::{blocking, log_rust_error};
use crate::batch::FfmpegCapabilities;
use crate::capabilities::CapabilityStore;
use crate::error_log::{ErrorEntry, ErrorLog, SharedErrorLog};
use crate::shutdown::Closing;
use tauri::{AppHandle, Manager, Runtime};

async fn with_error_log<R: Runtime, T: Send + 'static>(
    app: &AppHandle<R>,
    command: &'static str,
    work: impl FnOnce(&ErrorLog) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    blocking(app, command, move |app| {
        let log = app.state::<SharedErrorLog>();
        let guard = log.lock().map_err(|error| error.to_string())?;
        work(&guard)
    })
    .await
}

#[tauri::command]
pub async fn report_error<R: Runtime>(
    app: AppHandle<R>,
    source: String,
    message: String,
    context: Option<serde_json::Value>,
    stack: Option<String>,
) -> Result<ErrorEntry, String> {
    with_error_log(&app, "report_error", move |log| {
        log.report(&source, "error", &message, context, stack)
    })
    .await
}

#[tauri::command]
pub async fn get_error_log<R: Runtime>(app: AppHandle<R>) -> Result<Vec<ErrorEntry>, String> {
    with_error_log(&app, "get_error_log", |log| log.list()).await
}

#[tauri::command]
pub async fn get_error_log_path<R: Runtime>(app: AppHandle<R>) -> Result<String, String> {
    with_error_log(&app, "get_error_log_path", |log| Ok(log.log_path())).await
}

#[tauri::command]
pub async fn clear_error_log<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    with_error_log(&app, "clear_error_log", |log| log.clear()).await
}

#[tauri::command]
pub async fn check_ffmpeg<R: Runtime>(app: AppHandle<R>) -> Result<bool, String> {
    blocking(
        &app,
        "check_ffmpeg",
        |app| match crate::video::FfmpegTools::locate() {
            Ok(_) => Ok(true),
            Err(error) => {
                log_rust_error(app, "check_ffmpeg", &error);
                Ok(false)
            }
        },
    )
    .await
}

/// What this ffmpeg can do. Slow only the first time for a given build: the
/// answer is remembered between runs.
#[tauri::command]
pub async fn get_ffmpeg_capabilities<R: Runtime>(
    app: AppHandle<R>,
) -> Result<FfmpegCapabilities, String> {
    read_capabilities(&app, "get_ffmpeg_capabilities", CapabilityStore::get).await
}

/// Ignores the remembered answer, e.g. after installing a GPU driver.
#[tauri::command]
pub async fn redetect_ffmpeg_capabilities<R: Runtime>(
    app: AppHandle<R>,
) -> Result<FfmpegCapabilities, String> {
    read_capabilities(
        &app,
        "redetect_ffmpeg_capabilities",
        CapabilityStore::redetect,
    )
    .await
}

async fn read_capabilities<R: Runtime>(
    app: &AppHandle<R>,
    command: &'static str,
    read: fn(&CapabilityStore) -> Result<FfmpegCapabilities, String>,
) -> Result<FfmpegCapabilities, String> {
    blocking(app, command, move |app| {
        Ok(
            read(&app.state::<CapabilityStore>()).unwrap_or_else(|error| {
                log_rust_error(app, command, &error);
                FfmpegCapabilities::default()
            }),
        )
    })
    .await
}

/// What the UI needs to talk about updates without hardcoding a repository.
#[derive(serde::Serialize)]
pub struct UpdateContext {
    pub current_version: String,
    /// True when this build was signed and given an update endpoint.
    pub updater_configured: bool,
    /// Releases page of whichever repository published this build.
    pub releases_url: Option<String>,
    /// Repository this build came from, for the "view on GitHub" link.
    pub repository_url: Option<String>,
}

/// Derives the repository from the updater endpoint baked into the build, so a
/// fork points at its own releases with nothing to edit by hand.
fn releases_url_from_endpoint(endpoint: &str) -> Option<String> {
    let marker = "/releases/";
    let index = endpoint.find(marker)?;
    Some(format!("{}/releases", &endpoint[..index]))
}

/// The answer to the `window-closing` event, once nothing is left to save.
#[tauri::command]
pub fn confirm_closing<R: Runtime>(app: AppHandle<R>, saved: bool) {
    app.state::<Closing>().window_answered(saved);
}

#[tauri::command]
pub fn get_update_context<R: Runtime>(app: AppHandle<R>) -> Result<UpdateContext, String> {
    let updater = app
        .config()
        .plugins
        .0
        .get("updater")
        .cloned()
        .unwrap_or(serde_json::Value::Null);

    let endpoint = updater
        .get("endpoints")
        .and_then(|endpoints| endpoints.as_array())
        .and_then(|endpoints| endpoints.first())
        .and_then(|endpoint| endpoint.as_str())
        .map(str::to_string);

    let releases_url = endpoint.as_deref().and_then(releases_url_from_endpoint);
    let repository_url = releases_url
        .as_deref()
        .and_then(|url| url.strip_suffix("/releases").map(str::to_string))
        // Builds without an updater still know where they came from: build.rs
        // records it from CI or from the git remote.
        .or_else(|| option_env!("QMO_REPOSITORY_URL").map(str::to_string));

    Ok(UpdateContext {
        current_version: app.package_info().version.to_string(),
        updater_configured: endpoint.is_some(),
        releases_url,
        repository_url,
    })
}

#[cfg(test)]
mod tests {
    use super::releases_url_from_endpoint;

    #[test]
    fn derives_the_releases_page_from_the_update_endpoint() {
        assert_eq!(
            releases_url_from_endpoint(
                "https://github.com/someone/quick-media-organizer/releases/latest/download/latest.json"
            )
            .as_deref(),
            Some("https://github.com/someone/quick-media-organizer/releases")
        );
        assert_eq!(
            releases_url_from_endpoint("https://example.com/feed.json"),
            None
        );
    }

    #[test]
    fn the_build_records_where_it_came_from() {
        // build.rs resolves this from CI or the git remote; a checkout without
        // either simply has no link to show.
        if let Some(url) = option_env!("QMO_REPOSITORY_URL") {
            assert!(
                url.starts_with("https://"),
                "unexpected repository url: {url}"
            );
            assert!(
                !url.ends_with(".git"),
                "the .git suffix must be stripped: {url}"
            );
        }
    }
}
