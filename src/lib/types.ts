export type SortMode = "exif_date" | "file_name" | "modified_date";
export type RenameMode = "free" | "prefix_counter";
export type LayoutMode = "sidebar" | "bottom";
export type MediaKind = "single" | "live_photo";

export interface MediaItem {
  id: string;
  paths: string[];
  file_name: string;
  extension: string;
  exif_date?: string | null;
  modified_at?: string | null;
  size_bytes: number;
  is_video: boolean;
  kind: MediaKind;
  width?: number | null;
  height?: number | null;
  duration_ms?: number | null;
}

/// Answer of `list_queue_items`.
export interface QueueItems {
  items: MediaItem[];
  /// `id` of the ones already dealt with.
  processed: string[];
}

/// What the backend only knows after opening the file.
export interface MediaDetails {
  captured_at: string | null;
  width: number | null;
  height: number | null;
  duration_ms: number | null;
}

export interface SessionStats {
  renamed: number;
  trashed: number;
  moved: number;
  skipped: number;
}

export interface FrontendState {
  workspace_id?: string | null;
  folder_path?: string | null;
  current_index: number;
  total: number;
  item?: MediaItem | null;
  sort_mode: SortMode;
  scan_recursive: boolean;
  rename_mode: RenameMode;
  armed_folder?: string | null;
  recent_folders: string[];
  favorite_folders: string[];
  existing_subfolders: string[];
  stats: SessionStats;
  session_complete?: boolean;
  session_reset?: boolean;
  resume_from?: number | null;
  subfolder_media_count?: number | null;
}

export interface ActionResult {
  success: boolean;
  /// Names a message in i18n/; the backend never sends wording.
  message_key: string;
  message_args: Record<string, string>;
  undo_history_trimmed: boolean;
  /// Messages that go after the main one.
  notes: string[];
  state: FrontendState;
}

export type BlockAction =
  | { kind: "move"; folder: string }
  | { kind: "trash" }
  | { kind: "rename"; base: string; start: number };

/// The same to many files: all of them, or none.
export interface BlockRequest {
  /// The `id` of each item, in the order of the numbers.
  files: string[];
  action: BlockAction;
}

export interface UsedFile {
  id: string;
  name: string;
}

export interface BlockPreview {
  count: number;
  names: { id: string; from: string; to: string; to_id: string }[];
  sidecars: number;
  renamed: number;
  unchanged: number;
  in_use: UsedFile[];
  signature: string;
}

export interface BlockProgress {
  done: number;
  total: number;
  /// How much of the next file is done, from 0 to 1.
  part: number;
}

export interface AppSettings {
  locale: string;
  first_run_completed: boolean;
  favorite_folders: string[];
  layout_mode?: LayoutMode;
  show_metadata?: boolean;
  video_with_sound?: boolean;
  show_shortcuts?: boolean;
  preview_cache_gb?: number;
  last_folder_path?: string | null;
}

/// Answer of `get_storage_overview`.
export interface StorageOverview {
  data: StoragePlace;
  /// Cuts and clips that were not exported, of how many videos.
  edits: { count: number; bytes: number };
  cache: StoragePlace;
  /// Only those where the app has something.
  albums: AlbumStorage[];
  /// Names of the albums whose disk is not there.
  unavailable: string[];
}

export interface StoragePlace {
  path: string;
  bytes: number;
}

export interface AlbumStorage {
  name: string;
  path: string;
  /// One with backups, if there are any.
  folder: string | null;
  needed_count: number;
  needed_bytes: number;
  /// Backups that no history uses.
  orphans: StoredFile[];
  /// Originals that an interrupted operation left without their name.
  interrupted: StoredFile[];
}

export interface StoredFile {
  path: string;
  name: string;
  bytes: number;
}

/// Answer of `delete_orphan_backups`.
export interface FreedSpace {
  count: number;
  bytes: number;
  kept: number;
}

/// Something about the saved data the user has to know, not tied to a command.
export interface StorageNotice {
  /// Names a message in i18n/storage.ts.
  key: string;
  args: Record<string, string>;
}

export interface WorkspaceInfo {
  id: string;
  path: string;
  name: string;
  last_opened_at?: string | null;
  pinned: boolean;
  /// Missing until the folder is opened for the first time.
  summary?: { total: number; pending: number; stats: SessionStats } | null;
  availability: "available" | "unavailable" | "unknown";
}

/// Answer of `finalize_batch_job`.
export interface FinalizedBatch {
  state: FrontendState;
  notice?: StorageNotice | null;
}

export interface Bootstrap {
  settings: AppSettings;
  state: FrontendState;
  workspaces: WorkspaceInfo[];
  notices: StorageNotice[];
}

export type Locale = "en" | "es";

/// The file itself, the same video in another container, or a 540p version.
export type VideoPreviewMode = "native" | "proxy" | "light";

export interface VideoPreviewInfo {
  playback_path: string;
  poster_path?: string | null;
  mode: VideoPreviewMode;
}

export interface PhotoPreviewInfo {
  file: string | null;
  error: "unreadable" | "noFfmpeg" | "cancelled" | null;
}

/// Answer of `probe_media`.
export interface MediaProbe {
  duration_ms: number;
  width: number;
  height: number;
  fps: number;
  video_codec: string;
  audio_codec: string | null;
  /// Bits per second, of all the tracks. Not every container says it.
  audio_bit_rate: number | null;
  rotation: number;
  size_bytes: number;
  captured_at: string | null;
}

// --- Cutting videos ------------------------------------------------------

export interface KeepRange {
  start_ms: number;
  end_ms: number;
  name?: string | null;
}

export type CutDestination =
  | { mode: "sibling" }
  | { mode: "folder"; path: string }
  | { mode: "replace_original"; confirmed: boolean };

export interface CutRequest {
  source: string;
  /// What stays, in order and without overlaps unless `any_order`.
  keep: KeepRange[];
  /// They are clips: they go as listed, and may overlap.
  any_order?: boolean;
  /// Leaves the audio out.
  drop_audio?: boolean;
  output: "joined" | "separate";
  precision: { mode: "keyframe" } | { mode: "exact"; video: VideoSettings };
  destination: CutDestination;
}

/// Answer of `check_cut_names`: what the file of a cut would be called.
export interface ChosenName {
  wanted: string;
  /// Without the extension.
  name: string;
  file: string;
  /// Why it is not the name that was asked for.
  problem: "invalid" | "repeated" | "taken" | null;
}

export type EditMode = "parts" | "clips";

/// What has not been exported, as it is stored. Each mode has its own.
export interface VideoEdit {
  keep: KeepRange[];
  playhead_ms: number;
  exact: boolean;
  exported: boolean;
  mode: EditMode;
  clips: KeepRange[];
  /// Null for the usual one.
  clip_names: string | null;
}

/// Answer of `open_video_edit`.
export interface OpenedEdit {
  /// Tells two versions of the video apart.
  version: string;
  edit: VideoEdit | null;
  /// The cuts were made on another version of the video.
  changed: boolean;
}

export interface MediaFileDiagnosis {
  issue: "empty" | "too_small" | "content_mismatch" | "unknown";
  size_bytes: number;
}

// --- Batch optimization / conversion -------------------------------------

export type BatchMediaType = "video" | "image";
export type VideoCodec = "h264" | "h265" | "av1" | "copy";
export type ImageFormat = "jpeg" | "webp" | "avif" | "png" | "keep";
export type AudioMode = "copy" | "aac" | "drop";
export type ConflictPolicy = "skip" | "rename" | "overwrite";
export type BatchItemState =
  | "pending"
  | "running"
  | "done"
  | "skipped"
  | "failed"
  | "cancelled";

export interface VideoSettings {
  codec: VideoCodec;
  crf: number;
  speed_preset: string;
  max_height?: number | null;
  max_fps?: number | null;
  audio: AudioMode;
  audio_bitrate_kbps: number;
  faststart: boolean;
  keep_metadata: boolean;
  hardware_acceleration: HardwareAcceleration;
}

export type HardwareAcceleration =
  | "auto"
  | "software"
  | "nvidia"
  | "intel"
  | "amd"
  | "video_toolbox"
  | "vaapi";

export type VideoBackend = Exclude<HardwareAcceleration, "auto">;

export interface VideoBackendCapability {
  backend: VideoBackend;
  codecs: VideoCodec[];
  available: boolean;
  reason?: string | null;
}

export interface ImageConvertSettings {
  format: ImageFormat;
  quality: number;
  max_edge?: number | null;
  keep_metadata: boolean;
}

export type OutputMode =
  | { mode: "subfolder"; name: string }
  | { mode: "custom_folder"; path: string }
  | { mode: "replace_original"; backup: boolean; confirmed: boolean };

export interface BatchSettings {
  video: VideoSettings;
  image: ImageConvertSettings;
  output: OutputMode;
  name_suffix?: string | null;
  on_conflict: ConflictPolicy;
  skip_if_larger: boolean;
  skip_if_savings_below_pct?: number | null;
  concurrency: number;
  preserve_timestamps: boolean;
}

export interface BatchItemStatus {
  id: string;
  source_path: string;
  file_name: string;
  media_type: BatchMediaType;
  state: BatchItemState;
  progress: number;
  size_before: number;
  size_after?: number | null;
  output_path?: string | null;
  error?: string | null;
  encoder_backend?: VideoBackend | null;
  fallback_reason?: string | null;
  /// Message keys of what the user should know about a finished item.
  notes: string[];
}

export type JobKind = "convert" | "cut";

/// Payload of `batch://item`.
export interface JobItemUpdate extends BatchItemStatus {
  job_id: string;
}

export interface BatchReplacement {
  backup_path: string;
  original_path: string;
  converted_path: string;
}

/// Payload of `batch://progress`.
export interface BatchProgressSummary {
  job_id: string;
  /// Not over yet. It may still be waiting for its turn: see `queued`.
  running: boolean;
  queued: boolean;
  cancelled: boolean;
  total: number;
  done: number;
  failed: number;
  skipped: number;
  bytes_before: number;
  bytes_after: number;
  /// Of the whole job, from 0 to 1.
  progress: number;
  /// Seconds of video done per second. Null if there is none, or not known yet.
  speed?: number | null;
  seconds_left?: number | null;
  /// A folder that is not there. The job goes on with `retry_batch_job`. If it
  /// is not `running` it was discarded, and is recorded when the disk is back.
  waiting_for?: string | null;
}

/// Payload of `batch://done`, and what the commands return.
export interface BatchJobStatus extends BatchProgressSummary {
  kind: JobKind;
  started_at: string;
  finished_at?: string | null;
  output_dir?: string | null;
  replaces_originals: boolean;
  items: BatchItemStatus[];
  replacements: BatchReplacement[];
  finalized: boolean;
  /// The workspace where the batch can be undone.
  workspace_id?: string | null;
  workspace_root?: string | null;
  /// How it was asked for, if it is a conversion.
  settings?: BatchSettings | null;
}

export interface BatchPreset {
  id: string;
  name: string;
  settings: BatchSettings;
}

export interface FfmpegCapabilities {
  available: boolean;
  h264: boolean;
  h265: boolean;
  av1: boolean;
  webp: boolean;
  avif: boolean;
  heic_decode: boolean;
  version?: string | null;
  video_backends: VideoBackendCapability[];
}

export interface BatchEstimate {
  bytes_before: number;
  estimated_bytes_after: number;
  sampled_files: number;
  total_files: number;
  failed_samples: number;
}
