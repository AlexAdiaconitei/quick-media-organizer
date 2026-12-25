import { listen, type UnlistenFn } from "@tauri-apps/api/event";

import {
  builtInPresets,
  cancelJob,
  defaultBatchSettings,
  isTauriAvailable,
  listJobs,
  matchingPreset,
  retryJob,
  shouldFinalizeRecoveredJob,
  startCut,
  startJob,
} from "../batch";
import type {
  BatchJobStatus,
  BatchProgressSummary,
  BatchSettings,
  CutRequest,
  JobItemUpdate,
  MediaItem,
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

/// The queue of conversions and cuts, and the batch panel, as the rest of the
/// app sees them. Jobs never stop the user from organizing: the backend only
/// refuses to touch the files that one is using.
export class Jobs {
  panelOpen = $state(false);
  /// In the order they run. Includes the last ones that are over.
  list = $state<BatchJobStatus[]>([]);
  readonly pending = $derived(this.list.filter((job) => job.running));
  readonly running = $derived(this.pending.length > 0);
  /// Those that are over but could not be recorded: the user has to help.
  unrecorded = $state.raw<string[]>([]);
  /// Records a job that is over in the open workspace. Set by `Workspace`.
  finalize: (job: BatchJobStatus) => Promise<void> = async () => {};

  /// Files handed to the panel; null means "use the open queue".
  items = $state<MediaItem[] | null>(null);
  autoStart = $state(false);
  /// Settings for the quick picker in the Optimize tab, handed to the batch
  /// panel when the user runs it or opens the advanced view.
  quickSettings = $state<BatchSettings>(defaultBatchSettings());
  /// Preset ids do not depend on the language, only their names do.
  readonly quickPresetId = $derived(
    matchingPreset(builtInPresets("en"), this.quickSettings)?.id ?? null,
  );
  /// Screenshot mode only.
  demoStep = $state<"select" | "settings" | "run" | null>(null);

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

  cancel(id: string): Promise<void> {
    return cancelJob(id);
  }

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
    const index = this.list.findIndex((job) => job.job_id === finished.job_id);
    if (index < 0) this.list.push(finished);
    else this.list[index] = finished;
    this.#touch(finished.job_id);
    const job = this.find(finished.job_id);
    if (job && shouldFinalizeRecoveredJob(job)) await this.#record(job);
  }

  openPanel = () => {
    this.items = null;
    this.autoStart = false;
    this.panelOpen = true;
    void this.recordFinished();
  };

  /// "Advanced options" hands the current file and the quick settings over to
  /// the full panel.
  openFor(item: MediaItem | null | undefined, autoStart = false) {
    if (!item) return;
    this.items = [item];
    this.autoStart = autoStart;
    this.panelOpen = true;
  }

  /// The files chosen in the grid.
  openForMany(items: readonly MediaItem[]) {
    this.openPanel();
    if (items.length > 0) this.items = [...items];
  }

  closePanel() {
    this.panelOpen = false;
    this.items = null;
    this.autoStart = false;
  }
}
