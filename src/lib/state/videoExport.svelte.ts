import { backupFolders, builtInPresetsFor, estimateBatch, defaultBatchSettings } from "../batch";
import { joinTouching } from "../editor/fastCut";
import { invokeLogged } from "../errorReporter";
import type {
  BatchJobStatus,
  BatchPreset,
  CutDestination,
  CutRequest,
  Locale,
  OpenedEdit,
  VideoSettings,
} from "../types";
import type { Jobs } from "./jobs.svelte";
import type { VideoEditing } from "./videoEditing.svelte";

export type ExportDestination = "sibling" | "folder" | "replace";

/// How to write the edited video, and the job that does it.
export class VideoExport {
  open = $state(false);
  /// Without its extension, which depends on what the video holds.
  name = $state("");
  destination = $state<ExportDestination>("sibling");
  folder = $state<string | null>(null);
  compress = $state(false);
  presetId = $state("builtin-balanced");
  /// Saved by the user in the batch panel.
  savedPresets = $state.raw<BatchPreset[]>([]);
  /// Where the original goes if it is replaced. Null while it is not known.
  backupFolder = $state<string | null>(null);
  starting = $state(false);
  /// Why it could not start, as a message key or as it came.
  error = $state<string | null>(null);
  /// Null while it is not known.
  estimatedBytes = $state<number | null>(null);
  estimating = $state(false);

  #jobId = $state<string | null>(null);
  readonly job: BatchJobStatus | null = $derived.by(() => this.#jobs.find(this.#jobId));
  readonly item = $derived(this.job?.items[0] ?? null);
  readonly running = $derived(this.starting || !!this.job?.running);
  /// Only re-encoding can compress, and then cuts are exact.
  readonly reencodes = $derived.by(() => this.compress || this.#editing.exact);

  #editing: VideoEditing;
  #jobs: Jobs;
  #onReplaced: (path: string) => void;
  #estimates = 0;

  constructor(editing: VideoEditing, jobs: Jobs, onReplaced: (path: string) => void) {
    this.#editing = editing;
    this.#jobs = jobs;
    this.#onReplaced = onReplaced;
    this.name = `${editing.name.replace(/\.[^.]+$/, "")}_cut`;
    // The user left while it was being exported, and is back.
    const pending = jobs.pending.find(
      ({ kind, items }) => kind === "cut" && items[0]?.source_path === editing.path,
    );
    if (pending) void this.#follow(pending.job_id);
  }

  async #follow(id: string) {
    this.#jobId = id;
    const { items, replaces_originals } = await this.#jobs.over(id);
    const [item] = items;
    if (item?.state !== "done") this.#editing.markExported(false);
    else if (replaces_originals && item.output_path) this.#onReplaced(item.output_path);
  }

  /// Those that re-encode the video: copying it does not compress anything.
  presets(locale: Locale): BatchPreset[] {
    return [...builtInPresetsFor(locale, "video"), ...this.savedPresets].filter(
      ({ settings }) => settings.video.codec !== "copy",
    );
  }

  show = () => {
    if (!this.#editing.canExport) return;
    this.#editing.timeline?.pause();
    this.error = null;
    this.open = true;
    this.estimate();
    void this.#findBackupFolder();
    invokeLogged<BatchPreset[]>("get_batch_presets")
      .then((presets) => (this.savedPresets = presets))
      // The ones that come with the app are enough.
      .catch(() => {});
  };

  async #findBackupFolder() {
    this.backupFolder = null;
    try {
      [this.backupFolder] = await backupFolders("cut", [this.#editing.path]);
    } catch (error) {
      this.error = String(error);
    }
  }

  close = () => {
    this.open = false;
    this.#editing.root?.focus();
  };

  setExact(exact: boolean) {
    this.#editing.exact = exact;
    if (!exact) this.compress = false;
    this.estimate();
  }

  setCompress(compress: boolean) {
    this.compress = compress;
    if (compress) this.#editing.exact = true;
    this.estimate();
  }

  setPreset(id: string) {
    this.presetId = id;
    this.estimate();
  }

  /// A copy keeps the size of each second. Re-encoding has to be tried out on
  /// some samples of the video.
  estimate() {
    const ticket = ++this.#estimates;
    this.estimatedBytes = null;
    this.estimating = this.reencodes;
    if (!this.reencodes) return;
    const { path, finalMs, media } = this.#editing;
    estimateBatch([path], { ...defaultBatchSettings(), video: this.#videoSettings() })
      .then(({ estimated_bytes_after, failed_samples }) => {
        if (ticket !== this.#estimates || failed_samples > 0) return;
        this.estimatedBytes = (estimated_bytes_after * finalMs) / Math.max(1, media?.duration_ms ?? 1);
      })
      .catch(() => {})
      .finally(() => {
        if (ticket === this.#estimates) this.estimating = false;
      });
  }

  /// The preset, or something close to the original when only the cut matters.
  #videoSettings(): VideoSettings {
    // Names do not matter here.
    const preset = this.compress && this.presets("en").find(({ id }) => id === this.presetId);
    if (preset) return preset.settings.video;
    const hevc = this.#editing.media?.video_codec === "hevc";
    return {
      ...defaultBatchSettings().video,
      codec: hevc ? "h265" : "h264",
      crf: hevc ? 20 : 18,
      speed_preset: "fast",
      max_height: null,
      audio: "copy",
    };
  }

  request(): CutRequest {
    const keep = joinTouching(this.#editing.parts).map(({ startMs, endMs }) => ({
      start_ms: startMs,
      end_ms: endMs,
      name: null as string | null,
    }));
    if (keep[0]) keep[0].name = this.name.trim() || null;
    const destinations: Record<ExportDestination, CutDestination> = {
      sibling: { mode: "sibling" },
      folder: { mode: "folder", path: this.folder ?? "" },
      replace: { mode: "replace_original", confirmed: true },
    };
    return {
      source: this.#editing.path,
      keep,
      output: "joined",
      precision: this.reencodes
        ? { mode: "exact", video: this.#videoSettings() }
        : { mode: "keyframe" },
      destination: destinations[this.destination],
    };
  }

  /// Replacing has to be confirmed before calling this.
  start = async () => {
    if (this.running) return;
    this.starting = true;
    this.error = null;
    const editing = this.#editing;
    try {
      const { version } = await invokeLogged<OpenedEdit>("open_video_edit", { path: editing.path });
      if (editing.version && version !== editing.version) {
        editing.videoChanged(version);
        this.open = false;
        return;
      }
      const job = await this.#jobs.startCut(this.request());
      // In what replaces the video, they are already made.
      editing.markExported(this.destination === "replace");
      void this.#follow(job.job_id);
      if (this.open) this.close();
    } catch (error) {
      this.error = String(error);
    } finally {
      this.starting = false;
    }
  };

  /// The fast cut was refused: the same one, re-encoding.
  retryExact = () => {
    this.#editing.exact = true;
    void this.start();
  };

  cancel = () => {
    if (this.#jobId) void this.#jobs.cancel(this.#jobId);
  };

  /// Takes the outcome off the screen.
  dismiss = () => {
    this.#jobId = null;
    this.error = null;
  };
}
