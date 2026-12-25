<script lang="ts">
  /// The queue, with what can be done with each job.
  import { openPath, revealItemInDir } from "@tauri-apps/plugin-opener";

  import { isProblem, jobName, jobOutcome } from "../batch";
  import { format, t } from "../i18n";
  import { getApp } from "../state/app.svelte";
  import type { BatchJobStatus } from "../types";
  import JobDetails from "./JobDetails.svelte";

  /// With little room, each one shows its files only when asked to.
  let { folded = false }: { folded?: boolean } = $props();

  const app = getApp();
  const { jobs, notices, preferences } = app;

  const uid = $props.id();
  const locale = $derived(preferences.locale);
  /// The user opens and closes them. Until then, one alone is open.
  let chosen = $state<string | null>();
  const unfolded = $derived(
    chosen === undefined && !folded && jobs.shown.length === 1 ? jobs.shown[0].job_id : chosen,
  );
  let retrying = $state<string | null>(null);

  const isUnrecorded = (job: BatchJobStatus) => jobs.unrecorded.includes(job.job_id);
  const outputs = (job: BatchJobStatus) =>
    job.items.flatMap((item) => (item.state === "done" && item.output_path) || []);

  function stateOf(job: BatchJobStatus): string {
    if (isUnrecorded(job)) return t(locale, "jobs.unrecorded");
    if (!job.running) return jobOutcome(locale, job);
    if (jobs.stopping.has(job.job_id)) return t(locale, "batch.run.cancelling");
    if (job.waiting_for) return t(locale, "jobs.diskAway");
    if (job.queued) return t(locale, "batch.run.statePending");
    return `${Math.floor(job.progress * 100)}%`;
  }

  async function attempt(work: () => Promise<unknown>) {
    try {
      await work();
    } catch (error) {
      notices.fail(error);
    }
  }

  const canRetry = (job: BatchJobStatus) =>
    job.running ? !!job.waiting_for : isUnrecorded(job) || jobs.canRepeat(job);

  async function retry(job: BatchJobStatus) {
    retrying = job.job_id;
    await attempt(async () => {
      if (job.running) await jobs.retry(job.job_id);
      else if (isUnrecorded(job)) await jobs.recordFinished();
      else chosen = (await jobs.repeat(job)).job_id;
    });
    retrying = null;
  }

  /// The file, or the folder if there are several.
  function showResult(job: BatchJobStatus) {
    const files = outputs(job);
    return attempt(() =>
      files.length === 1 || !job.output_dir ? revealItemInDir(files[0]) : openPath(job.output_dir),
    );
  }
</script>

<ul class="jobs">
  {#each jobs.shown as job (job.job_id)}
    {@const name = jobName(locale, job)}
    {@const open = unfolded === job.job_id}
    {@const failed = !job.running && (isUnrecorded(job) || job.items.some(isProblem))}
    <li class="job-item">
      <div class="row">
        <button
          type="button"
          class="job"
          aria-expanded={open}
          aria-controls="{uid}-{job.job_id}"
          onclick={() => (chosen = open ? null : job.job_id)}
        >
          <span class="chevron" aria-hidden="true"></span>
          <span class="name">{name}</span>
          <span class={["job-state", { failed }]}>{stateOf(job)}</span>
        </button>
        {#if canRetry(job)}
          <button
            type="button"
            class="ghost-btn small"
            disabled={retrying === job.job_id || jobs.stopping.has(job.job_id)}
            aria-label={format(locale, "jobs.retryOf", { name })}
            onclick={() => retry(job)}
          >
            {t(locale, "jobs.retry")}
          </button>
        {/if}
        {#if job.running}
          <button
            type="button"
            class="ghost-btn small"
            disabled={jobs.stopping.has(job.job_id)}
            aria-label={format(locale, "jobs.cancel", { name })}
            onclick={() => attempt(() => jobs.cancel(job.job_id))}
          >
            {t(locale, "batch.run.cancel")}
          </button>
        {:else if outputs(job).length > 0}
          <button
            type="button"
            class="ghost-btn small"
            aria-label={format(locale, "jobs.openOf", { name })}
            onclick={() => showResult(job)}
          >
            {t(locale, "jobs.open")}
          </button>
        {/if}
      </div>
      {#if job.running && !job.queued && !job.waiting_for}
        <div
          class="progress-bar"
          role="progressbar"
          aria-label={name}
          aria-valuenow={Math.floor(job.progress * 100)}
        >
          <div class="progress-fill" style:width="{job.progress * 100}%"></div>
        </div>
      {/if}
      <div id="{uid}-{job.job_id}" hidden={!open}>
        {#if open}
          <JobDetails
            {locale}
            {job}
            unrecorded={isUnrecorded(job)}
            onError={(error) => notices.fail(error)}
          />
        {/if}
      </div>
    </li>
  {/each}
</ul>

<style>
  .jobs {
    display: grid;
    gap: 0.4rem;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .job-item {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
  }

  .row {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    padding-right: 0.5rem;
  }

  .job {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 0.6rem;
    min-width: 0;
    min-height: 2.75rem;
    padding: 0.4rem 0.35rem 0.4rem 0.75rem;
    border: 0;
    border-radius: var(--radius);
    background: none;
    color: inherit;
    font-size: 0.85rem;
    text-align: left;
  }

  .job:hover {
    background: var(--surface-hover);
  }

  .chevron {
    flex: none;
    width: 6px;
    height: 6px;
    border-right: 1.5px solid var(--muted);
    border-bottom: 1.5px solid var(--muted);
    transform: rotate(-45deg);
  }

  [aria-expanded="true"] .chevron {
    transform: rotate(45deg);
  }

  .name {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .job-state {
    color: var(--muted);
    font-variant-numeric: tabular-nums;
    text-align: right;
  }

  .job-state.failed {
    color: var(--danger);
  }

  .progress-bar {
    margin: 0 0.75rem 0.6rem;
  }
</style>
