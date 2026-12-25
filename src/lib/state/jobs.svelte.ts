import { listen, type UnlistenFn } from "@tauri-apps/api/event";

import {
  builtInPresets,
  cancelJob,
  isProblem,
  defaultBatchSettings,
  isTauriAvailable,
  listJobs,
  matchingPreset,
  retryJob,
  shouldFinalizeRecoveredJob,
  startCut,
  startJob,
} from "../batch";
import { invokeLogged } from "../errorReporter";
import type {
  BatchItemStatus,
  BatchJobStatus,
  BatchProgressSummary,
  BatchSettings,
  CutRequest,
  JobItemUpdate,
  OpenedEdit,
} from "../types";

/// The one that matters most: working, then waiting for its disk, then over
/// but impossible to record.
export function jobToShow(jobs: BatchJobStatus[], unrecorded: string[]): BatchJobStatus | null {
  const pending = jobs.filter((job) => job.running);
  return (
    pending.find((job) => !job.waiting_for) ??
    pending[0] ??
    jobs.find((job) => unrecorded.includes(job.job_id)) ??
    null
  );
}

/// What is left to do of a cut that is over. Each part of a separate one is an
/// item.
export function remainingCut(request: CutRequest, job: BatchJobStatus): CutRequest {
  if (request.output !== "separate") return request;
  return { ...request, keep: request.keep.filter((_, index) => job.items[index]?.state !== "done") };
}

const isLeft = (item: BatchItemStatus) => item.state === "cancelled" || isProblem(item);

/// The queue of conversions and cuts, as the whole app sees it. Jobs never stop
/// the user from organizing: the backend only refuses to touch the files that
/// one is using.
export class Jobs {
  /// The list of jobs, over whatever is on screen.
  panelOpen = $state(false);
  /// What opens it, to go back there.
  button = $state.raw<HTMLElement | null>(null);
  /// In the order they run. Includes the last ones that are over.
  list = $state<BatchJobStatus[]>([]);
  readonly pending = $derived(this.list.filter((job) => job.running));
  readonly running = $derived(this.pending.length > 0);
  /// Those that are over but could not be recorded: the user has to help.
  unrecorded = $state.raw<string[]>([]);
  /// The user has seen how these ended and does not want them any more.
  hidden = $state.raw<ReadonlySet<string>>(new Set());
  /// First those to do, in their order, and then the last ones that are over.
  readonly shown = $derived([
    ...this.pending,
    ...this.list.filter((job) => !job.running && !this.hidden.has(job.job_id)).reverse(),
  ]);
  /// The one that is being worked on.
  readonly current = $derived(this.pending.find((job) => !job.queued && !job.waiting_for) ?? null);
  /// Told to stop, and not over yet.
  stopping = $state.raw<ReadonlySet<string>>(new Set());
  /// Records a job that is over in the open workspace. Set by `Workspace`.
  finalize: (job: BatchJobStatus) => Promise<void> = async () => {};

  /// A job ended just now. Set by `App`.
  onFinished: (job: BatchJobStatus) => void = () => {};
  /// Another job does what one had left. Set by `App`.
  onRepeated: (from: BatchJobStatus, to: BatchJobStatus) => void = () => {};

  /// Settings for the quick picker in the Optimize tab, handed to the batch
  /// view when the user opens the advanced options.
  quickSettings = $state<BatchSettings>(defaultBatchSettings());
  /// Preset ids do not depend on the language, only their names do.
  readonly quickPresetId = $derived(
    matchingPreset(builtInPresets("en"), this.quickSettings)?.id ?? null,
  );

  /// For each `refresh` that has no answer yet, the jobs that changed since it
  /// was asked for: what it says about them is old.
  #changed = new Set<Set<string>>();

  /// What each cut started from this window was asked to do, and on which
  /// version of the video, to do again what failed.
  readonly cuts = new Map<string, { request: CutRequest; version: string }>();

  /// See `over`.
  #waiting = new Map<string, (job: BatchJobStatus) => void>();

  #setKnown = () => {};
  /// Settles when the jobs of the last run are on the list, or cannot be.
  readonly known = new Promise<void>((resolve) => (this.#setKnown = resolve));

  /// Follows the queue until the returned function is called.
  follow(): () => void {
    if (!isTauriAvailable()) return () => {};
    const listeners: Promise<UnlistenFn>[] = [
      listen<JobItemUpdate>("batch://item", ({ payload }) => this.applyItem(payload)),
      listen<BatchProgressSummary>("batch://progress", ({ payload }) =>
        this.applyProgress(payload),
      ),
      listen<BatchJobStatus>("batch://done", ({ payload }) => void this.applyDone(payload)),
    ];
    // Jobs of the last run, or from before the window was reloaded. Asked for
    // once nothing can be missed.
    void Promise.all(listeners)
      .then(() => this.refresh())
      .finally(this.#setKnown);
    return () => {
      for (const listener of listeners) void listener.then((stop) => stop());
    };
  }

  find(id: string | null): BatchJobStatus | null {
    return this.list.find((job) => job.job_id === id) ?? null;
  }

  async start(paths: string[], settings: BatchSettings): Promise<BatchJobStatus> {
    return this.#add(await startJob(paths, settings));
  }

  async startCut(request: CutRequest, version = ""): Promise<BatchJobStatus> {
    const job = this.#add(await startCut(request));
    this.cuts.set(job.job_id, { request, version });
    return job;
  }

  #add(job: BatchJobStatus): BatchJobStatus {
    // A short one can be over before this answer arrives.
    if (!this.find(job.job_id)) this.list.push(job);
    this.#touch(job.job_id);
    return job;
  }

  /// Settles when a job is over and what it did has been recorded, or could
  /// not be.
  over(id: string): Promise<BatchJobStatus> {
    const job = this.find(id);
    if (job && !job.running && (job.finalized || this.unrecorded.includes(id))) {
      return Promise.resolve(job);
    }
    return new Promise((resolve) => this.#waiting.set(id, resolve));
  }

  /// Fails if the disk that the job waits for is still not there.
  async retry(id: string) {
    await retryJob(id);
    await this.refresh();
  }

  async cancel(id: string) {
    this.stopping = new Set([...this.stopping, id]);
    try {
      await cancelJob(id);
    } catch (error) {
      this.#stopped(id);
      throw error;
    }
  }

  #stopped(id: string) {
    this.stopping = new Set([...this.stopping].filter((other) => other !== id));
  }

  /// Something of it was not done, and it is known how to ask for it again.
  /// What a cut was asked to do is only known until the app is closed.
  canRepeat(job: BatchJobStatus): boolean {
    if (job.running || !job.items.some(isLeft)) return false;
    return job.kind === "cut" ? this.cuts.has(job.job_id) : !!job.settings;
  }

  /// A new job with the files that failed or were cancelled, set up like the
  /// one they were in, which is no longer shown.
  async repeat(job: BatchJobStatus): Promise<BatchJobStatus> {
    const again = await this.#repeat(job);
    this.hide(job.job_id);
    this.onRepeated(job, again);
    return again;
  }

  async #repeat(job: BatchJobStatus): Promise<BatchJobStatus> {
    const cut = this.cuts.get(job.job_id);
    if (!cut) {
      const paths = job.items.filter(isLeft).map((item) => item.source_path);
      return this.start(paths, $state.snapshot(job.settings) ?? defaultBatchSettings());
    }
    const { request, version } = cut;
    const now = await invokeLogged<OpenedEdit>("open_video_edit", { path: request.source });
    // The cuts would no longer be where the user put them.
    if (version && now.version !== version) throw "jobs.videoChanged";
    return this.startCut(remainingCut(request, job), version);
  }

  hide(id: string) {
    this.cuts.delete(id);
    this.hidden = new Set([...this.hidden, id]);
  }

  /// All that are over, except those that the user still has to help.
  hideFinished = () => {
    for (const { job_id, running } of this.list) {
      if (!running && !this.unrecorded.includes(job_id)) this.hide(job_id);
    }
  };

  async refresh() {
    const changed = new Set<string>();
    this.#changed.add(changed);
    let known: BatchJobStatus[];
    try {
      known = await listJobs();
    } finally {
      this.#changed.delete(changed);
    }
    const newer = this.list.filter((job) => changed.has(job.job_id));
    const isNew = (job: BatchJobStatus) => known.every((other) => other.job_id !== job.job_id);
    this.list = [
      ...known.map((job) => newer.find((other) => other.job_id === job.job_id) ?? job),
      ...newer.filter(isNew),
    ];
    await this.recordFinished();
  }

  #touch(id: string) {
    for (const changed of this.#changed) changed.add(id);
  }

  async #record(job: BatchJobStatus) {
    await this.finalize(job);
    const others = this.unrecorded.filter((id) => id !== job.job_id);
    this.unrecorded = job.finalized ? others : [...others, job.job_id];
    this.#touch(job.job_id);
    this.#waiting.get(job.job_id)?.(job);
    this.#waiting.delete(job.job_id);
  }

  /// A job whose undo could not be saved keeps its files until it can. Called
  /// again whenever the reason may be gone.
  async recordFinished() {
    for (const job of this.list) {
      if (shouldFinalizeRecoveredJob(job)) await this.#record(job);
    }
  }

  applyItem({ job_id, ...item }: JobItemUpdate) {
    const items = this.find(job_id)?.items;
    const index = items?.findIndex((other) => other.id === item.id) ?? -1;
    if (items && index >= 0) items[index] = item;
    this.#touch(job_id);
  }

  applyProgress(summary: BatchProgressSummary) {
    const job = this.find(summary.job_id);
    this.#touch(summary.job_id);
    if (job) Object.assign(job, summary);
    else void this.refresh();
  }

  async applyDone(finished: BatchJobStatus) {
    this.#stopped(finished.job_id);
    const index = this.list.findIndex((job) => job.job_id === finished.job_id);
    if (index < 0) this.list.push(finished);
    else this.list[index] = finished;
    this.#touch(finished.job_id);
    const job = this.find(finished.job_id);
    if (!job || !shouldFinalizeRecoveredJob(job)) return;
    await this.#record(job);
    this.onFinished(job);
  }

  openPanel = () => {
    this.panelOpen = true;
    void this.recordFinished();
  };

  closePanel = () => {
    this.panelOpen = false;
  };
}
