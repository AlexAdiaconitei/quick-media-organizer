<script lang="ts">
  import { format, t, type Locale } from "../i18n";
  import type { BatchJobStatus } from "../types";

  let {
    locale,
    jobs,
    current,
    cancelling,
    onSelect,
    onCancel,
    onRetry,
  }: {
    locale: Locale;
    /// Those that are not over, in the order they run.
    jobs: BatchJobStatus[];
    current: string | null;
    cancelling: Set<string>;
    onSelect: (id: string) => void;
    onCancel: (id: string) => void;
    /// Only for those that wait for their disk.
    onRetry: (id: string) => void;
  } = $props();

  function name(job: BatchJobStatus): string {
    if (job.kind === "cut") {
      const source = job.items[0]?.source_path.split(/[\\/]/).pop() ?? "";
      return format(locale, "batch.queue.cut", { name: source });
    }
    if (job.total === 1) return job.items[0]?.file_name ?? "";
    return format(locale, "batch.queue.files", { count: job.total });
  }
</script>

<section class="job-queue" aria-labelledby="job-queue-title">
  <h3 id="job-queue-title">{t(locale, "batch.queue.title")}</h3>
  <ol>
    {#each jobs as job (job.job_id)}
      {@const stopping = cancelling.has(job.job_id)}
      <li>
        <button
          type="button"
          class="job"
          aria-current={job.job_id === current}
          onclick={() => onSelect(job.job_id)}
        >
          <span class="job-name">{name(job)}</span>
          <span class="job-state">
            {#if job.waiting_for}
              {t(locale, "batch.queue.folderAway")}
            {:else if job.queued}
              {t(locale, "batch.run.statePending")}
            {:else}
              {Math.floor(job.progress * 100)}%
            {/if}
          </span>
        </button>
        {#if job.waiting_for}
          <button
            type="button"
            class="ghost-btn"
            disabled={stopping}
            aria-label={format(locale, "batch.queue.retryJob", { name: name(job) })}
            onclick={() => onRetry(job.job_id)}
          >
            {t(locale, "batch.queue.retry")}
          </button>
        {/if}
        <button
          type="button"
          class="ghost-btn"
          disabled={stopping}
          aria-label={format(locale, "batch.queue.cancel", { name: name(job) })}
          onclick={() => onCancel(job.job_id)}
        >
          {t(locale, stopping ? "batch.run.cancelling" : "batch.run.cancel")}
        </button>
      </li>
    {/each}
  </ol>
</section>

<style>
  .job-queue {
    margin: 0.5rem 0 1rem;
  }

  h3 {
    margin: 0 0 6px;
    font-size: 13px;
  }

  ol {
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-height: 24vh;
    margin: 0;
    padding: 0;
    overflow-y: auto;
    list-style: none;
  }

  li {
    display: flex;
    gap: 8px;
  }

  .job {
    display: flex;
    flex: 1;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    min-width: 0;
    padding: 6px 10px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: none;
    color: inherit;
    font: inherit;
    font-size: 13px;
    text-align: left;
    cursor: pointer;
  }

  .job[aria-current="true"] {
    background: rgba(122, 162, 247, 0.14);
  }

  .ghost-btn {
    flex-shrink: 0;
    padding: 6px 12px;
    font-size: 12px;
  }

  .job-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .job-state {
    flex-shrink: 0;
    font-variant-numeric: tabular-nums;
    opacity: 0.72;
  }
</style>
