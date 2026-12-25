import type { IconName } from "./components/icons";
import { invokeLogged } from "./errorReporter";
import { format, t, translate, type Locale } from "./i18n";
import type {
  BatchJobStatus,
  BatchEstimate,
  BatchItemStatus,
  BatchPreset,
  BatchSettings,
  CutRequest,
  FfmpegCapabilities,
  ImageFormat,
  MediaItem,
  QueueItems,
} from "./types";

/// Where the originals would be kept if a job replaced them.
export function backupFolders(kind: BatchJobStatus["kind"], paths: string[]): Promise<string[]> {
  return invokeLogged<string[]>("get_backup_folders", { kind, paths });
}

/// False in a plain browser (`pnpm dev` without the Tauri shell): there is no
/// IPC bridge, so invoke/listen would throw on every call.
export function isTauriAvailable(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export function defaultBatchSettings(): BatchSettings {
  return {
    video: {
      codec: "h265",
      crf: 28,
      speed_preset: "medium",
      max_height: 1080,
      max_fps: null,
      audio: "aac",
      audio_bitrate_kbps: 128,
      faststart: true,
      keep_metadata: true,
      hardware_acceleration: "auto",
    },
    image: {
      format: "jpeg",
      quality: 85,
      max_edge: null,
      keep_metadata: true,
    },
    output: { mode: "subfolder", name: "_optimized" },
    name_suffix: null,
    on_conflict: "rename",
    skip_if_larger: true,
    skip_if_savings_below_pct: 5,
    concurrency: 2,
    preserve_timestamps: true,
  };
}

/// Presets shipped with the app. Their names are translated at render time.
export function builtInPresets(locale: Locale): BatchPreset[] {
  const base = defaultBatchSettings();
  return [
    {
      id: "builtin-max-savings",
      name: t(locale, "batch.settings.presetMaxSavings"),
      settings: {
        ...base,
        video: { ...base.video, codec: "h265", crf: 28, max_height: 1080 },
      },
    },
    {
      id: "builtin-balanced",
      name: t(locale, "batch.settings.presetBalanced"),
      settings: {
        ...base,
        video: { ...base.video, codec: "h264", crf: 23, max_height: null },
      },
    },
    {
      id: "builtin-remux",
      name: t(locale, "batch.settings.presetRemux"),
      settings: {
        ...base,
        video: { ...base.video, codec: "copy", audio: "copy" },
        skip_if_savings_below_pct: null,
      },
    },
    {
      id: "builtin-heic-jpeg",
      name: t(locale, "batch.settings.presetHeicJpeg"),
      settings: {
        ...base,
        image: { ...base.image, format: "jpeg", quality: 90, max_edge: null },
      },
    },
    {
      id: "builtin-web-images",
      name: t(locale, "batch.settings.presetWebImages"),
      settings: {
        ...base,
        image: { ...base.image, format: "webp", quality: 80, max_edge: 2560 },
      },
    },
  ];
}

const PRESET_ICONS: Record<string, IconName> = {
  "builtin-max-savings": "compress",
  "builtin-balanced": "balance",
  "builtin-remux": "bolt",
  "builtin-heic-jpeg": "photo",
  "builtin-web-images": "world",
};

/// Those of the user have one in common.
export const presetIcon = (id: string): IconName => PRESET_ICONS[id] ?? "save";

const VIDEO_PRESET_IDS = ["builtin-max-savings", "builtin-balanced", "builtin-remux"];

/// Presets that make sense for one kind of file, for the compact picker in the
/// side panel.
export function builtInPresetsFor(
  locale: Locale,
  kind: "video" | "image",
): BatchPreset[] {
  return builtInPresets(locale).filter((preset) =>
    kind === "video"
      ? VIDEO_PRESET_IDS.includes(preset.id)
      : !VIDEO_PRESET_IDS.includes(preset.id),
  );
}

/// Settings coming back from disk may name a destructive output mode; it is
/// downgraded so the confirmation dialog has to be answered again.
export function sanitizeStoredSettings(settings: BatchSettings): BatchSettings {
  const defaults = defaultBatchSettings();
  settings = {
    ...defaults,
    ...settings,
    video: { ...defaults.video, ...settings.video },
    image: { ...defaults.image, ...settings.image },
  };
  if (settings.output.mode === "replace_original") {
    return { ...settings, output: { mode: "subfolder", name: "_optimized" } };
  }
  return settings;
}

/// Only the parts a preset actually defines: output folder, concurrency and
/// naming are the user's own choices and must not break the match.
function profileFingerprint(settings: BatchSettings): string {
  return stableStringify([
    settings.video,
    settings.image,
    settings.skip_if_savings_below_pct,
  ]);
}

function stableStringify(value: unknown): string {
  if (Array.isArray(value)) return `[${value.map(stableStringify).join(",")}]`;
  if (value && typeof value === "object") {
    const entries = Object.entries(value as Record<string, unknown>).sort(
      ([a], [b]) => a.localeCompare(b),
    );
    return `{${entries.map(([k, v]) => `${k}:${stableStringify(v)}`).join(",")}}`;
  }
  return JSON.stringify(value) ?? "null";
}

/// Which preset the current settings correspond to, so the UI can say so
/// instead of leaving the user guessing after values change.
export function matchingPreset(
  presets: BatchPreset[],
  settings: BatchSettings,
): BatchPreset | null {
  const current = profileFingerprint(settings);
  return presets.find((preset) => profileFingerprint(preset.settings) === current) ?? null;
}

export function formatSize(bytes: number): string {
  if (bytes >= 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(2)} GB`;
  if (bytes >= 1024 ** 2) return `${(bytes / 1024 ** 2).toFixed(1)} MB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${bytes} B`;
}

export function savingsPercent(before: number, after: number): number {
  if (before <= 0) return 0;
  return Math.max(0, Math.round(100 - (after * 100) / before));
}

/// Every file the selection touches. Live Photos carry two paths and must be
/// converted together, otherwise the pair breaks.
export function selectedPaths(items: readonly MediaItem[], selected: ReadonlySet<string>): string[] {
  return items
    .filter((item) => selected.has(item.id))
    .flatMap((item) => item.paths);
}

/// Whether a scanned folder owns this item, so toggling "Include subfolders"
/// can replace exactly the items that came from a folder scan and leave files
/// added one by one (or inherited from the open queue) alone.
export function itemIsInsideFolder(item: MediaItem, folder: string): boolean {
  const root = normalizePath(folder).replace(/\/+$/, "");
  if (!root) return false;
  return item.paths.some((path) => {
    const file = normalizePath(path);
    return file.startsWith(`${root}/`);
  });
}

/// Windows paths mix separators and cases; comparing them raw made the same
/// folder look like two different roots.
function normalizePath(path: string): string {
  return path.replace(/\\/g, "/").toLowerCase();
}

/// Whether the batch panel should reload its list from the editor's queue.
/// The panel must follow the folder the editor has open, but must not throw
/// away folders and files the user added inside it, so a reseed happens only
/// when there is nothing to lose or the editor has moved elsewhere.
export function shouldReseedQueue(input: {
  hasQueue: boolean;
  /// A single file handed in by "optimize this file": that file is the source.
  hasInitialItems: boolean;
  itemCount: number;
  /// The folder the current list came from.
  seededFolder: string | null;
  /// The folder the editor has open now.
  queueFolder: string | null;
}): boolean {
  if (input.hasInitialItems) return false;
  if (!input.hasQueue) return false;
  if (input.itemCount === 0) return true;
  return input.seededFolder !== input.queueFolder;
}

/// Rebuilds the list after "Include subfolders" flipped. Items outside every
/// scanned folder are kept as-is with their selection; items the fresh scan
/// returned start selected, which is what makes the counter move when the
/// toggle adds subfolder files.
export function applyRescan(
  current: readonly MediaItem[],
  scannedFolders: string[],
  rescanned: MediaItem[],
  selected: ReadonlySet<string>,
): { items: MediaItem[]; selected: Set<string> } {
  const kept = current.filter(
    (item) => !scannedFolders.some((folder) => itemIsInsideFolder(item, folder)),
  );
  const keptIds = new Set(kept.map((item) => item.id));
  const items = dedupeItems([...kept, ...rescanned]);
  return {
    items,
    selected: new Set(
      items
        .filter((item) => (keptIds.has(item.id) ? selected.has(item.id) : true))
        .map((item) => item.id),
    ),
  };
}

export function dedupeItems(items: MediaItem[]): MediaItem[] {
  const seen = new Set<string>();
  return items.filter((item) => {
    if (seen.has(item.id)) return false;
    seen.add(item.id);
    return true;
  });
}

export async function loadCapabilities(): Promise<FfmpegCapabilities> {
  return invokeLogged<FfmpegCapabilities>("get_ffmpeg_capabilities");
}

export async function loadQueueItems(): Promise<MediaItem[]> {
  return (await invokeLogged<QueueItems>("list_queue_items")).items;
}

export async function pickFiles(): Promise<MediaItem[]> {
  const paths = await invokeLogged<string[]>("pick_media_files");
  if (paths.length === 0) return [];
  return invokeLogged<MediaItem[]>("describe_media_paths", { paths });
}

export async function scanFolder(
  path: string,
  recursive: boolean,
  excludeDirs: string[],
  excludeDirNames: string[] = [],
): Promise<MediaItem[]> {
  return invokeLogged<MediaItem[]>("scan_folder_media", {
    path,
    recursive,
    excludeDirs,
    excludeDirNames,
  });
}

export async function startJob(
  paths: string[],
  settings: BatchSettings,
): Promise<BatchJobStatus> {
  return invokeLogged<BatchJobStatus>("start_batch_job", { paths, settings });
}

export async function startCut(request: CutRequest): Promise<BatchJobStatus> {
  return invokeLogged<BatchJobStatus>("start_cut_job", { request });
}

export async function cancelJob(jobId: string): Promise<void> {
  await invokeLogged("cancel_batch_job", { jobId });
}

/// For one with `waiting_for`. Fails if its folder is still not there.
export async function retryJob(jobId: string): Promise<BatchJobStatus> {
  return invokeLogged<BatchJobStatus>("retry_batch_job", { jobId });
}

/// Every job that is not over, and the last ones that are, in order.
export async function listJobs(): Promise<BatchJobStatus[]> {
  return invokeLogged<BatchJobStatus[]>("list_jobs");
}

/// A completion event can be missed while the webview is closed or reloading.
/// Reattaching must run the same finalization path as the live event so undo
/// state and the open queue stay in sync.
export function shouldFinalizeRecoveredJob(job: BatchJobStatus): boolean {
  return !job.running && !job.finalized;
}

/// What a job is about: its file, or how many it has.
export function jobName(locale: Locale, { kind, items, total }: BatchJobStatus): string {
  if (kind === "cut") {
    const source = items[0]?.source_path.split(/[\\/]/).pop() ?? "";
    return format(locale, "jobs.cut", { name: source });
  }
  if (total === 1) return items[0]?.file_name ?? "";
  return format(locale, "jobs.files", { count: total });
}

/// Skipping is only a problem when it was not by choice: another job had the
/// file.
export function isProblem({ state, error }: BatchItemStatus): boolean {
  return state === "failed" || error === "jobs.fileInUse";
}

/// How a job that is over went, in a few words.
export function jobOutcome(locale: Locale, job: BatchJobStatus): string {
  const problems = job.items.filter(isProblem).length;
  if (problems > 0 && job.total === 1) return t(locale, "batch.run.stateFailed");
  if (problems > 0) return format(locale, "jobs.someFailed", { count: problems, total: job.total });
  if (job.cancelled) return t(locale, "batch.run.stateCancelled");
  if (job.done === 0) return t(locale, "batch.run.stateSkipped");
  const saved = job.kind === "cut" ? 0 : savingsPercent(job.bytes_before, job.bytes_after);
  return saved > 0
    ? format(locale, "jobs.doneSmaller", { percent: saved })
    : t(locale, "batch.run.stateDone");
}

/// Why a file could not be done, and what to do. What FFmpeg says is not for
/// the user: it goes in the tooltip and in the copied details.
export function problemOf(locale: Locale, { error }: BatchItemStatus): string {
  const known = error ? translate(locale, error) : "";
  return known && known !== error ? known : t(locale, "batch.run.unknownProblem");
}

/// `45 s`, `2:05 min` or `1:02 h`.
export function formatTimeLeft(seconds: number): string {
  const whole = Math.max(1, Math.round(seconds));
  const pad = (value: number) => String(value).padStart(2, "0");
  if (whole < 60) return `${whole} s`;
  if (whole < 3600) return `${Math.floor(whole / 60)}:${pad(whole % 60)} min`;
  const minutes = Math.round(whole / 60);
  return `${Math.floor(minutes / 60)}:${pad(minutes % 60)} h`;
}

export function formatFailureReport(items: BatchItemStatus[]): string {
  return items
    .map((item) =>
      [
        item.file_name,
        item.source_path,
        item.encoder_backend ? `Encoder: ${item.encoder_backend}` : null,
        item.fallback_reason ? `Fallback: ${item.fallback_reason}` : null,
        item.error ?? "Unknown error",
      ]
        .filter(Boolean)
        .join("\n"),
    )
    .join("\n\n");
}

export async function estimateBatch(
  paths: string[],
  settings: BatchSettings,
): Promise<BatchEstimate> {
  return invokeLogged<BatchEstimate>("estimate_batch_size", { paths, settings });
}

/// How much of the source's EXIF survives a conversion to `format`.
///
/// ffmpeg writes none itself; the backend splices the block back in for the
/// containers it can rewrite (see `can_carry_exif` in
/// `src-tauri/src/metadata.rs`). This mirrors that list so the settings form
/// never promises what the conversion cannot deliver.
export type MetadataFate = "kept" | "dropped" | "depends-on-source";

export function metadataFate(format: ImageFormat): MetadataFate {
  switch (format) {
    case "jpeg":
    case "webp":
    case "png":
      return "kept";
    case "avif":
      return "dropped";
    // "Keep the source format" lands on whatever the file already was.
    case "keep":
      return "depends-on-source";
  }
}
