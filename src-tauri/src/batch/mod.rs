//! Jobs over the user's files: conversions and cuts.
//!
//! [`desktop`] starts them and records what they did, [`queue`] decides whose
//! turn it is, [`runner`] works through the files of one, and [`checkpoint`]
//! lets it go on after the app was closed.

pub mod checkpoint;
mod cutting;
pub mod desktop;
pub mod estimate;
pub mod ffmpeg_args;
#[cfg(test)]
mod ffmpeg_smoke;
mod pace;
pub mod queue;
pub mod reach;
pub mod report;
pub mod runner;
pub mod video_backend;

use crate::storage::WorkspaceId;
use serde::{Deserialize, Serialize};

use crate::cut::Fingerprint;
pub use queue::JobQueue;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum JobKind {
    /// Optimizes or converts files. One item per file.
    #[default]
    Convert,
    /// Cuts one video. One item per file it writes.
    Cut,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BatchMediaType {
    Video,
    Image,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum VideoCodec {
    H264,
    #[default]
    H265,
    Av1,
    /// Stream copy: only remux (fast, lossless, small savings).
    Copy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum HardwareAcceleration {
    #[default]
    Auto,
    Software,
    Nvidia,
    Intel,
    Amd,
    VideoToolbox,
    Vaapi,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoBackend {
    Software,
    Nvidia,
    Intel,
    Amd,
    VideoToolbox,
    Vaapi,
}

impl VideoBackend {
    pub fn is_hardware(self) -> bool {
        self != Self::Software
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VideoBackendCapability {
    pub backend: VideoBackend,
    pub codecs: Vec<VideoCodec>,
    pub available: bool,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ImageFormat {
    #[default]
    Jpeg,
    Webp,
    Avif,
    Png,
    /// Keep the source format, only re-encode/resize.
    Keep,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AudioMode {
    Copy,
    #[default]
    Aac,
    Drop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ConflictPolicy {
    Skip,
    #[default]
    Rename,
    Overwrite,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum OutputMode {
    /// Write next to the source, inside `<source dir>/<name>`.
    Subfolder {
        #[serde(default = "default_subfolder")]
        name: String,
    },
    /// Write every result into one folder chosen by the user.
    CustomFolder { path: String },
    /// Destructive: replace the source file. Requires an explicit confirmation
    /// from the UI dialog; the backend refuses `confirmed: false`.
    ReplaceOriginal {
        #[serde(default = "default_true")]
        backup: bool,
        #[serde(default)]
        confirmed: bool,
    },
}

fn default_subfolder() -> String {
    "_optimized".to_string()
}

fn default_true() -> bool {
    true
}

impl Default for OutputMode {
    fn default() -> Self {
        Self::Subfolder {
            name: default_subfolder(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VideoSettings {
    #[serde(default)]
    pub codec: VideoCodec,
    #[serde(default = "default_crf")]
    pub crf: u8,
    #[serde(default = "default_speed_preset")]
    pub speed_preset: String,
    #[serde(default)]
    pub max_height: Option<u32>,
    #[serde(default)]
    pub max_fps: Option<u32>,
    #[serde(default)]
    pub audio: AudioMode,
    #[serde(default = "default_audio_bitrate")]
    pub audio_bitrate_kbps: u32,
    #[serde(default = "default_true")]
    pub faststart: bool,
    #[serde(default = "default_true")]
    pub keep_metadata: bool,
    #[serde(default)]
    pub hardware_acceleration: HardwareAcceleration,
}

fn default_crf() -> u8 {
    28
}

fn default_speed_preset() -> String {
    "medium".to_string()
}

fn default_audio_bitrate() -> u32 {
    128
}

impl Default for VideoSettings {
    fn default() -> Self {
        Self {
            codec: VideoCodec::default(),
            crf: default_crf(),
            speed_preset: default_speed_preset(),
            max_height: Some(1080),
            max_fps: None,
            audio: AudioMode::default(),
            audio_bitrate_kbps: default_audio_bitrate(),
            faststart: true,
            keep_metadata: true,
            hardware_acceleration: HardwareAcceleration::Auto,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImageSettings {
    #[serde(default)]
    pub format: ImageFormat,
    #[serde(default = "default_image_quality")]
    pub quality: u8,
    #[serde(default)]
    pub max_edge: Option<u32>,
    #[serde(default = "default_true")]
    pub keep_metadata: bool,
}

fn default_image_quality() -> u8 {
    85
}

impl Default for ImageSettings {
    fn default() -> Self {
        Self {
            format: ImageFormat::default(),
            quality: default_image_quality(),
            max_edge: None,
            keep_metadata: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BatchSettings {
    #[serde(default)]
    pub video: VideoSettings,
    #[serde(default)]
    pub image: ImageSettings,
    #[serde(default)]
    pub output: OutputMode,
    #[serde(default)]
    pub name_suffix: Option<String>,
    #[serde(default)]
    pub on_conflict: ConflictPolicy,
    #[serde(default = "default_true")]
    pub skip_if_larger: bool,
    #[serde(default = "default_min_savings")]
    pub skip_if_savings_below_pct: Option<u8>,
    #[serde(default = "default_concurrency")]
    pub concurrency: usize,
    #[serde(default = "default_true")]
    pub preserve_timestamps: bool,
}

fn default_min_savings() -> Option<u8> {
    Some(5)
}

pub fn default_concurrency() -> usize {
    std::thread::available_parallelism()
        .map(|n| (n.get() / 2).max(1))
        .unwrap_or(1)
        .min(8)
}

impl Default for BatchSettings {
    fn default() -> Self {
        Self {
            video: VideoSettings::default(),
            image: ImageSettings::default(),
            output: OutputMode::default(),
            name_suffix: None,
            on_conflict: ConflictPolicy::default(),
            skip_if_larger: true,
            skip_if_savings_below_pct: default_min_savings(),
            concurrency: default_concurrency(),
            preserve_timestamps: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BatchItemState {
    Pending,
    Running,
    Done,
    Skipped,
    Failed,
    Cancelled,
}

impl BatchItemState {
    pub fn is_over(self) -> bool {
        !matches!(self, Self::Pending | Self::Running)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchItemStatus {
    pub id: String,
    pub source_path: String,
    pub file_name: String,
    pub media_type: BatchMediaType,
    pub state: BatchItemState,
    pub progress: f32,
    pub size_before: u64,
    pub size_after: Option<u64>,
    pub output_path: Option<String>,
    pub error: Option<String>,
    #[serde(default)]
    pub encoder_backend: Option<VideoBackend>,
    #[serde(default)]
    pub fallback_reason: Option<String>,
    /// Keys of messages about a result that is good but needs a remark.
    #[serde(default)]
    pub notes: Vec<String>,
}

impl BatchItemStatus {
    pub fn new(source: &str, media_type: BatchMediaType, size_before: u64) -> Self {
        let name = std::path::Path::new(source).file_name();
        Self {
            id: source.to_string(),
            source_path: source.to_string(),
            file_name: name.map_or(source.into(), |name| name.to_string_lossy().into_owned()),
            media_type,
            state: BatchItemState::Pending,
            progress: 0.0,
            size_before,
            size_after: None,
            output_path: None,
            error: None,
            encoder_backend: None,
            fallback_reason: None,
            notes: Vec::new(),
        }
    }
}

/// What `batch://item` carries.
#[derive(Debug, Clone, Serialize)]
pub struct ItemUpdate<'a> {
    pub job_id: &'a str,
    #[serde(flatten)]
    pub item: &'a BatchItemStatus,
}

/// One in-place replacement, kept so the session can register it for undo.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchReplacement {
    /// Backup copy of the original file.
    pub backup_path: String,
    /// Where the original lived (undo restores the backup here).
    pub original_path: String,
    /// File written by the conversion; undo removes it when it differs from
    /// `original_path` (format changed, e.g. .heic -> .jpg).
    pub converted_path: String,
    /// That file as it was left, so that undo only deletes it if it is still
    /// the same one. Missing in checkpoints from 0.2.0.
    #[serde(default)]
    pub converted_file: Option<Fingerprint>,
    /// Only in cuts: see [`crate::cut::CutReport::note`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchJobStatus {
    pub job_id: String,
    #[serde(default)]
    pub kind: JobKind,
    /// There is work left. Also true while it waits for its turn.
    pub running: bool,
    /// Waiting for the jobs before it.
    #[serde(default)]
    pub queued: bool,
    /// Of the whole job, from 0 to 1.
    #[serde(default)]
    pub progress: f32,
    /// Seconds of video per second. `None` with photos, or while unknown.
    #[serde(default)]
    pub speed: Option<f32>,
    /// `None` until there is something to go by.
    #[serde(default)]
    pub seconds_left: Option<u64>,
    pub cancelled: bool,
    pub total: usize,
    pub done: usize,
    pub failed: usize,
    pub skipped: usize,
    pub bytes_before: u64,
    pub bytes_after: u64,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub output_dir: Option<String>,
    pub replaces_originals: bool,
    pub items: Vec<BatchItemStatus>,
    #[serde(default)]
    pub replacements: Vec<BatchReplacement>,
    /// The result is recorded in the workspace and can be undone.
    #[serde(default)]
    pub finalized: bool,
    /// The workspace that was open at the start, where it can be undone.
    /// Missing in checkpoints from 0.2.0.
    #[serde(default)]
    pub workspace_id: Option<WorkspaceId>,
    /// Where its album was then. It can be located elsewhere before the batch
    /// is recorded.
    #[serde(default)]
    pub workspace_root: Option<String>,
    /// Of a conversion, to ask for the files that failed again.
    #[serde(default)]
    pub settings: Option<BatchSettings>,
    /// A folder that is not there. The job goes on with `retry_batch_job`, or
    /// when the app starts and finds it. With `running` it is also `queued`;
    /// without, it was discarded, and what it had done is recorded then.
    #[serde(default)]
    pub waiting_for: Option<String>,
}

impl BatchJobStatus {
    /// Lightweight snapshot for the frequent `batch://progress` event.
    pub fn summary(&self) -> BatchProgressSummary {
        BatchProgressSummary {
            job_id: self.job_id.clone(),
            running: self.running,
            queued: self.queued,
            progress: self.progress,
            speed: self.speed,
            seconds_left: self.seconds_left,
            waiting_for: self.waiting_for.clone(),
            cancelled: self.cancelled,
            total: self.total,
            done: self.done,
            failed: self.failed,
            skipped: self.skipped,
            bytes_before: self.bytes_before,
            bytes_after: self.bytes_after,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchProgressSummary {
    pub job_id: String,
    pub running: bool,
    pub queued: bool,
    pub progress: f32,
    pub speed: Option<f32>,
    pub seconds_left: Option<u64>,
    pub waiting_for: Option<String>,
    pub cancelled: bool,
    pub total: usize,
    pub done: usize,
    pub failed: usize,
    pub skipped: usize,
    pub bytes_before: u64,
    pub bytes_after: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchPreset {
    pub id: String,
    pub name: String,
    pub settings: BatchSettings,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchEstimate {
    pub bytes_before: u64,
    pub estimated_bytes_after: u64,
    pub sampled_files: usize,
    pub total_files: usize,
    pub failed_samples: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FfmpegCapabilities {
    pub available: bool,
    pub h264: bool,
    pub h265: bool,
    pub av1: bool,
    pub webp: bool,
    pub avif: bool,
    pub heic_decode: bool,
    #[serde(default)]
    pub video_backends: Vec<VideoBackendCapability>,
    pub version: Option<String>,
}

#[cfg(test)]
mod settings_compatibility_tests {
    use super::*;

    #[test]
    fn saved_video_settings_without_hardware_preference_migrate_to_auto() {
        let settings: VideoSettings = serde_json::from_value(serde_json::json!({
            "codec": "h265",
            "crf": 28,
            "speed_preset": "medium",
            "audio": "aac",
            "audio_bitrate_kbps": 128,
            "faststart": true,
            "keep_metadata": true
        }))
        .unwrap();

        assert_eq!(settings.hardware_acceleration, HardwareAcceleration::Auto);
    }
}
