use crate::cut::Fingerprint;
use crate::queue_order::QueueOrder;
use crate::storage::Identity;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[derive(Default)]
pub enum SortMode {
    #[default]
    ExifDate,
    FileName,
    ModifiedDate,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[derive(Default)]
pub enum RenameMode {
    #[default]
    Free,
    PrefixCounter,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[derive(Default)]
pub enum LayoutMode {
    #[default]
    Sidebar,
    Bottom,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    Single,
    LivePhoto,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaItem {
    pub id: String,
    pub paths: Vec<String>,
    pub file_name: String,
    pub extension: String,
    pub exif_date: Option<String>,
    pub modified_at: Option<String>,
    pub size_bytes: u64,
    pub is_video: bool,
    pub kind: MediaKind,
    /// As shown, after any rotation stored in the file.
    pub width: Option<u32>,
    pub height: Option<u32>,
    #[serde(default)]
    pub duration_ms: Option<u64>,
}

/// Every file of the queue, in its order.
#[derive(Debug, Clone, Serialize)]
pub struct QueueItems {
    pub items: Vec<MediaItem>,
    /// `id` of the ones the user has already dealt with.
    pub processed: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoPreviewInfo {
    pub playback_path: String,
    pub poster_path: Option<String>,
    #[serde(rename = "mode")]
    pub preview_mode: VideoPreviewMode,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VideoPreviewMode {
    /// The file itself.
    Native,
    /// The same video in another container.
    Proxy,
    /// Re-encoded at 540p.
    Light,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaFileDiagnosis {
    pub issue: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrontendState {
    #[serde(default)]
    pub workspace_id: Option<String>,
    pub folder_path: Option<String>,
    pub current_index: usize,
    pub total: usize,
    pub item: Option<MediaItem>,
    pub sort_mode: SortMode,
    pub scan_recursive: bool,
    pub rename_mode: RenameMode,
    pub armed_folder: Option<String>,
    pub recent_folders: Vec<String>,
    pub favorite_folders: Vec<String>,
    pub existing_subfolders: Vec<String>,
    pub stats: SessionStats,
    #[serde(default)]
    pub session_complete: bool,
    /// True when a saved session position could not be restored (e.g. file renamed elsewhere).
    #[serde(default)]
    pub session_reset: bool,
    /// 1-based queue position when reopening a folder mid-session.
    #[serde(default)]
    pub resume_from: Option<usize>,
    /// Media files found in subfolders while scan_recursive is off.
    #[serde(default)]
    pub subfolder_media_count: Option<usize>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionStats {
    pub renamed: u32,
    pub trashed: u32,
    pub moved: u32,
    pub skipped: u32,
}

/// Outcome of a user action. The backend never builds a user-facing sentence:
/// it names a message and its placeholders, and the UI renders that in the
/// user's language (see `src/lib/i18n.ts`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionResult {
    pub success: bool,
    pub message_key: String,
    #[serde(default)]
    pub message_args: std::collections::HashMap<String, String>,
    /// The oldest undo entries were dropped to stay under the cap, and the UI
    /// should say so alongside the message.
    #[serde(default)]
    pub undo_history_trimmed: bool,
    /// Keys of shorter messages to show after the main one.
    #[serde(default)]
    pub notes: Vec<String>,
    pub state: FrontendState,
}

/// Every field defaults on its own, and the ones holding structured data are
/// read leniently. A single value this build cannot understand must never cost
/// the user the whole file: that is what made the first-run welcome screen
/// reappear and favourites vanish after an update.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default = "current_schema_version")]
    pub schema_version: u32,
    #[serde(default = "default_locale")]
    pub locale: String,
    #[serde(default)]
    pub first_run_completed: bool,
    #[serde(default, deserialize_with = "lenient")]
    pub favorite_folders: Vec<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub layout_mode: LayoutMode,
    #[serde(default = "default_show_metadata")]
    pub show_metadata: bool,
    #[serde(default)]
    pub video_with_sound: bool,
    /// The bar of shortcuts is unfolded.
    #[serde(default = "default_show_shortcuts")]
    pub show_shortcuts: bool,
    /// Room for the copies made to preview videos.
    #[serde(
        default = "default_preview_cache_gb",
        deserialize_with = "lenient_preview_cache_gb"
    )]
    pub preview_cache_gb: u32,
    #[serde(default)]
    pub last_folder_path: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub batch_presets: Vec<crate::batch::BatchPreset>,
    #[serde(default, deserialize_with = "lenient")]
    pub last_batch_settings: Option<crate::batch::BatchSettings>,
}

fn current_schema_version() -> u32 {
    crate::storage::json::SCHEMA_VERSION
}

fn default_show_metadata() -> bool {
    true
}

fn default_show_shortcuts() -> bool {
    true
}

fn default_preview_cache_gb() -> u32 {
    crate::preview::DEFAULT_CACHE_GB
}

fn lenient_preview_cache_gb<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<u32, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(u32::deserialize(value).unwrap_or_else(|_| default_preview_cache_gb()))
}

fn default_locale() -> String {
    "en".to_string()
}

/// Reads a field, or falls back to its default when the stored value no longer
/// fits the type. Used for the settings that carry nested structures, where a
/// renamed variant or a dropped field would otherwise abort the whole parse.
fn lenient<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned + Default,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(T::deserialize(value).unwrap_or_default())
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            schema_version: current_schema_version(),
            locale: "en".to_string(),
            first_run_completed: false,
            favorite_folders: Vec::new(),
            layout_mode: LayoutMode::default(),
            show_metadata: true,
            video_with_sound: false,
            show_shortcuts: true,
            preview_cache_gb: default_preview_cache_gb(),
            last_folder_path: None,
            batch_presets: Vec::new(),
            last_batch_settings: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UndoAction {
    Rename {
        moves: Vec<PathPair>,
        #[serde(default)]
        focus_paths: Vec<String>,
        #[serde(default)]
        stat_kind: UndoStatKind,
    },
    Trash {
        moves: Vec<PathPair>,
        #[serde(default)]
        focus_paths: Vec<String>,
        #[serde(default)]
        stat_kind: UndoStatKind,
    },
    MoveToFolder {
        moves: Vec<PathPair>,
        #[serde(default)]
        focus_paths: Vec<String>,
        #[serde(default)]
        stat_kind: UndoStatKind,
    },
    /// Written by the "gather to root" feature removed in 0.1.5. Never created
    /// any more, but sessions saved by an older build still carry these, so the
    /// variant stays deserializable. `AppState::open_folder` drops them from
    /// the stack and takes their moves back out of the counter they inflated.
    #[serde(rename = "flatten_to_root")]
    LegacyFlattenToRoot {
        moves: Vec<PathPair>,
        #[serde(default)]
        focus_paths: Vec<String>,
        #[serde(default)]
        stat_kind: UndoStatKind,
    },
    TrimVideo {
        moves: Vec<PathPair>,
        #[serde(default)]
        focus_paths: Vec<String>,
        #[serde(default)]
        stat_kind: UndoStatKind,
        /// The trimmed video as it was left, to notice if it is another one
        /// by the time of undoing. Older entries do not have it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        trimmed: Option<Fingerprint>,
    },
    /// Batch conversion that replaced originals in place. `moves` restores each
    /// backup over its original path; `remove_paths` holds every converted file
    /// that must be moved aside before the backups can be restored.
    ConvertMedia {
        moves: Vec<PathPair>,
        #[serde(default)]
        focus_paths: Vec<String>,
        #[serde(default)]
        stat_kind: UndoStatKind,
        #[serde(default)]
        remove_paths: Vec<String>,
        /// Each of `remove_paths` as it was left, in the same order: see
        /// `TrimVideo`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        fingerprints: Vec<Option<Fingerprint>>,
    },
    /// Many files that were renamed, deleted or moved at once.
    Block {
        moves: Vec<PathPair>,
        /// Of the file that was on screen, if it was one of them.
        #[serde(default)]
        focus_paths: Vec<String>,
        /// What was done to them.
        #[serde(default)]
        stat_kind: UndoStatKind,
        /// How many items they are: a Live Photo is one.
        #[serde(default)]
        count: u32,
        /// Which of the files were already dealt with before.
        #[serde(default)]
        processed: Vec<String>,
        /// Folders that did not exist, the outer ones first.
        #[serde(default)]
        created: Vec<String>,
    },
}

impl MediaItem {
    /// The same item under other names.
    pub fn set_paths(&mut self, paths: Vec<String>) {
        let shown = std::path::Path::new(&paths[0]);
        let text = |part: Option<&std::ffi::OsStr>| {
            let part = part.and_then(std::ffi::OsStr::to_str);
            part.unwrap_or_default().to_string()
        };
        self.file_name = text(shown.file_name());
        self.extension = text(shown.extension()).to_ascii_lowercase();
        self.is_video = crate::media::is_video_extension(&self.extension);
        self.id.clone_from(&paths[0]);
        self.paths = paths;
    }
}

impl UndoAction {
    pub fn moves(&self) -> &[PathPair] {
        let (Self::Rename { moves, .. }
        | Self::Trash { moves, .. }
        | Self::MoveToFolder { moves, .. }
        | Self::LegacyFlattenToRoot { moves, .. }
        | Self::TrimVideo { moves, .. }
        | Self::ConvertMedia { moves, .. }
        | Self::Block { moves, .. }) = self;
        moves
    }

    pub fn moves_mut(&mut self) -> &mut [PathPair] {
        let (Self::Rename { moves, .. }
        | Self::Trash { moves, .. }
        | Self::MoveToFolder { moves, .. }
        | Self::LegacyFlattenToRoot { moves, .. }
        | Self::TrimVideo { moves, .. }
        | Self::ConvertMedia { moves, .. }
        | Self::Block { moves, .. }) = self;
        moves
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UndoStatKind {
    #[default]
    None,
    Renamed,
    Trashed,
    Moved,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PathPair {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionData {
    /// 0 in the files that versions up to 0.2.0 left inside the album.
    #[serde(default)]
    pub schema_version: u32,
    #[serde(default)]
    pub saved_at: Option<String>,
    /// The album. Every other path is absolute in memory and relative to this
    /// one on disk: see `storage::paths`.
    pub folder_path: String,
    /// Tells apart two memory cards with the same path, should the registry
    /// have to be rebuilt from the sessions.
    #[serde(default)]
    pub identity: Identity,
    pub current_index: usize,
    #[serde(default)]
    pub current_item_paths: Vec<String>,
    pub sort_mode: SortMode,
    pub scan_recursive: bool,
    pub rename_mode: RenameMode,
    pub counter_map: std::collections::HashMap<String, u32>,
    pub recent_folders: Vec<String>,
    pub armed_folder: Option<String>,
    pub undo_stack: Vec<UndoAction>,
    pub stats: SessionStats,
    #[serde(default)]
    pub processed_paths: Vec<String>,
    /// `None` in what older versions saved, whose videos went by another date.
    #[serde(default)]
    pub queue_order: Option<QueueOrder>,
    /// The last block that this session knows how it ended: see `block`.
    #[serde(default)]
    pub last_block: Option<String>,
}
