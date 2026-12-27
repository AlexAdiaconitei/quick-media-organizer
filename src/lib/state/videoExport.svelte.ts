import { backupFolders, builtInPresetsFor, estimateBatch, defaultBatchSettings } from "../batch";
import type { Clip, Clips } from "../editor/clips";
import { joinTouching } from "../editor/fastCut";
import { invokeLogged } from "../errorReporter";
import type {
  BatchJobStatus,
  BatchPreset,
  ChosenName,
  CutDestination,
  CutRequest,
  Locale,
  OpenedEdit,
  VideoSettings,
} from "../types";
import { remainingCut, type Jobs } from "./jobs.svelte";
import type { VideoEditing } from "./videoEditing.svelte";

export type ExportDestination = "sibling" | "folder" | "replace";

/// How to write the edited video, and the job that does it.
export class VideoExport {
  open = $state(false);
  /// Without its extension, which depends on what the video holds.
  name = $state("");
  /// Only those that are checked, instead of all the clips.
  onlyChecked = $state(false);
  /// All the clips in one video, instead of one file each.
  joins = $state(false);
  /// Of the video with all the clips.
  joinedName = $state("");
  /// What the files of the clips will be called.
  clipNames = $state.raw<readonly ChosenName[]>([]);
  destination = $state<ExportDestination>("sibling");
  folder = $state<string | null>(null);
  compress = $state(false);
  /// Leave the audio out. Not what is heard in the editor.
  withoutSound = $state(false);
  readonly dropsAudio = $derived.by(() => this.withoutSound && this.#editing.hasSound);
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
  readonly items = $derived(this.job?.items ?? []);
  readonly item = $derived(this.items[0] ?? null);
  readonly running = $derived(this.starting || !!this.job?.running);
  /// Only re-encoding can compress, and then cuts are exact.
  readonly reencodes = $derived.by(() => this.compress || this.#editing.exact);

  /// Those to export, in the order of the list.
  readonly chosenClips: Clips = $derived.by(() => {
    const { clips } = this.#editing;
    return (this.onlyChecked ? clips?.checked : clips?.list) ?? [];
  });

  #editing: VideoEditing;
  #jobs: Jobs;
  #onReplaced: (path: string) => void;
  #estimates = 0;
  #checks = 0;

  constructor(editing: VideoEditing, jobs: Jobs, onReplaced: (path: string) => void) {
    this.#editing = editing;
    this.#jobs = jobs;
    this.#onReplaced = onReplaced;
    const stem = editing.name.replace(/\.[^.]+$/, "");
    this.name = `${stem}_cut`;
    this.joinedName = `${stem}_clips`;
    // The user left while it was being exported, and is back. If something
    // failed meanwhile, it can still be tried again.
    const unfinished = jobs.list.findLast(
      ({ job_id, kind, items, running }) =>
        kind === "cut" &&
        items[0]?.source_path === editing.path &&
        (running || (jobs.cuts.has(job_id) && items.some(({ state }) => state !== "done"))),
    );
    if (unfinished) void this.#follow(unfinished.job_id);
  }

  async #follow(id: string) {
    this.#jobId = id;
    const { items, replaces_originals } = await this.#jobs.over(id);
    // Clips say nothing about the cuts of the other mode.
    if (this.#jobs.cuts.get(id)?.request.any_order || items.length > 1) return;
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
    if (this.#editing.clipping) {
      const { checked = [], list = [] } = this.#editing.clips ?? {};
      this.onlyChecked = checked.length > 0 && checked.length < list.length;
      if (this.destination === "replace") this.destination = "sibling";
    } else {
      void this.#findBackupFolder();
    }
    this.open = true;
    this.estimate();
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

  setWithoutSound(withoutSound: boolean) {
    this.withoutSound = withoutSound;
    this.estimate();
  }

  setPreset(id: string) {
    this.presetId = id;
    this.estimate();
  }

  #wantedNames(): string[] {
    const { clips } = this.#editing;
    if (this.joins) return [this.joinedName.trim()];
    return this.chosenClips.map((clip: Clip) => clips?.nameOf(clip) ?? "");
  }

  /// Which names the files will really have, given what is in the folder. Call
  /// it from an effect: it depends on nearly every choice.
  checkNames() {
    const ticket = ++this.#checks;
    if (!this.#editing.clipping) return;
    this.#findNames(this.#wantedNames(), this.reencodes)
      .then((names) => {
        if (ticket === this.#checks) this.clipNames = names;
      })
      .catch((error) => {
        if (ticket === this.#checks) this.error = String(error);
      });
  }

  #findNames(names: string[], exact: boolean): Promise<ChosenName[]> {
    const folder = this.destination === "folder" ? this.folder : null;
    return invokeLogged("check_cut_names", { path: this.#editing.path, folder, exact, names });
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
    const settings = this.#pictureSettings();
    return this.dropsAudio ? { ...settings, audio: "drop" } : settings;
  }

  #pictureSettings(): VideoSettings {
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

  #precision(): CutRequest["precision"] {
    return this.reencodes ? { mode: "exact", video: this.#videoSettings() } : { mode: "keyframe" };
  }

  /// The names are the ones that were found free just now.
  #clipsRequest(names: readonly ChosenName[]): CutRequest {
    return {
      source: this.#editing.path,
      keep: this.chosenClips.map(({ startMs, endMs }, index) => ({
        start_ms: startMs,
        end_ms: endMs,
        name: names[index]?.name ?? null,
      })),
      any_order: true,
      drop_audio: this.dropsAudio,
      output: this.joins ? "joined" : "separate",
      precision: this.#precision(),
      destination:
        this.destination === "folder" ? { mode: "folder", path: this.folder ?? "" } : { mode: "sibling" },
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
      drop_audio: this.dropsAudio,
      output: "joined",
      precision: this.#precision(),
      destination: destinations[this.destination],
    };
  }

  /// Replacing has to be confirmed before calling this.
  start = () => {
    const { clipping, version } = this.#editing;
    return this.#start(version, async () =>
      clipping
        ? this.#clipsRequest(await this.#findNames(this.#wantedNames(), this.reencodes))
        : this.request(),
    );
  };

  /// `chosenOn` is the version of the video that the ranges are for.
  async #start(chosenOn: string, getRequest: () => Promise<CutRequest> | CutRequest) {
    if (this.running) return;
    this.starting = true;
    this.error = null;
    const editing = this.#editing;
    try {
      const { version } = await invokeLogged<OpenedEdit>("open_video_edit", { path: editing.path });
      if (chosenOn && version !== chosenOn) {
        editing.videoChanged(version);
        this.open = false;
        return;
      }
      const request = await getRequest();
      const job = await this.#jobs.startCut(request, version);
      // In what replaces the video, they are already made.
      if (!request.any_order) editing.markExported(request.destination.mode === "replace_original");
      void this.#follow(job.job_id);
      if (this.open) this.close();
    } catch (error) {
      this.error = String(error);
    } finally {
      this.starting = false;
    }
  }

  /// The clips that were not exported can be asked for again. Not after a
  /// restart: then nobody knows what they were.
  get canRetry(): boolean {
    const job = this.job;
    return !!job && !job.running && !!this.#jobs.cuts.get(job.job_id)?.request.any_order;
  }

  /// Only the ones that failed or were cancelled: the others are done.
  retry = (exact = false) => {
    const job = this.job;
    const cut = job && this.#jobs.cuts.get(job.job_id);
    if (!cut) return;
    if (exact) this.#editing.exact = true;
    const { request, version } = cut;
    const again = this.#start(version, () => ({
      ...remainingCut(request, job),
      precision: exact ? this.#precision() : request.precision,
    }));
    void again.then(() => {
      if (this.#jobId !== job.job_id) this.#jobs.hide(job.job_id);
    });
  };

  /// The fast cut was refused: the same one, re-encoding.
  retryExact = () => {
    if (this.canRetry) return this.retry(true);
    this.#editing.exact = true;
    // It may have been of clips that nobody remembers after a restart.
    if (this.#editing.clipping || !this.#jobs.cuts.has(this.#jobId ?? "")) this.show();
    else void this.start();
  };

  cancel = () => {
    if (this.#jobId) void this.#jobs.cancel(this.#jobId);
  };

  /// What was left of its job is done by another one, asked for elsewhere.
  replaceJob(from: string, to: string) {
    if (this.#jobId === from) void this.#follow(to);
  }

  /// Takes the outcome off the screen.
  dismiss = () => {
    if (this.#jobId) this.#jobs.hide(this.#jobId);
    this.#jobId = null;
    this.error = null;
  };
}
