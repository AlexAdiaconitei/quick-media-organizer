use super::log_rust_error;
use crate::batch::FfmpegCapabilities;
use crate::error_log::{ErrorEntry, SharedErrorLog};
use tauri::{AppHandle, State};

#[tauri::command]
pub fn report_error(
    log: State<'_, SharedErrorLog>,
    source: String,
    message: String,
    context: Option<serde_json::Value>,
    stack: Option<String>,
) -> Result<ErrorEntry, String> {
    log.lock()
        .map_err(|e| e.to_string())?
        .report(&source, "error", &message, context, stack)
}

#[tauri::command]
pub fn get_error_log(log: State<'_, SharedErrorLog>) -> Result<Vec<ErrorEntry>, String> {
    log.lock().map_err(|e| e.to_string())?.list()
}

#[tauri::command]
pub fn get_error_log_path(log: State<'_, SharedErrorLog>) -> Result<String, String> {
    Ok(log.lock().map_err(|e| e.to_string())?.log_path())
}

#[tauri::command]
pub fn clear_error_log(log: State<'_, SharedErrorLog>) -> Result<(), String> {
    log.lock().map_err(|e| e.to_string())?.clear()
}

#[tauri::command]
pub fn check_ffmpeg(log: State<'_, SharedErrorLog>) -> Result<bool, String> {
    match crate::video::FfmpegTools::locate() {
        Ok(_) => Ok(true),
        Err(error) => {
            log_rust_error(&log, "check_ffmpeg", &error);
            Ok(false)
        }
    }
}

#[tauri::command]
pub fn get_ffmpeg_capabilities(
    log: State<'_, SharedErrorLog>,
) -> Result<FfmpegCapabilities, String> {
    match crate::video::FfmpegTools::locate() {
        Ok(tools) => Ok(tools.capabilities()),
        Err(error) => {
            log_rust_error(&log, "get_ffmpeg_capabilities", &error);
            Ok(FfmpegCapabilities::default())
        }
    }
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

#[tauri::command]
pub fn get_update_context(app: AppHandle) -> Result<UpdateContext, String> {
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
