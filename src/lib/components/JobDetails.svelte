<script lang="ts">
  /// Everything there is to know about one job: how fast it goes, each file,
  /// and why some could not be done.
  import { formatFailureReport, formatSize, formatTimeLeft, isProblem, problemOf } from "../batch";
  import { format, t, translate, type Locale } from "../i18n";
  import type { BatchItemStatus, BatchJobStatus, VideoBackend } from "../types";

  let {
    locale,
    job,
    unrecorded = false,
    onError,
  }: {
    locale: Locale;
    job: BatchJobStatus;
    unrecorded?: boolean;
    onError: (error: unknown) => void;
  } = $props();

  const BACKENDS: Record<VideoBackend, string> = {
    software: "CPU",
    nvidia: "NVIDIA NVENC",
    intel: "Intel Quick Sync",
    amd: "AMD AMF",
    video_toolbox: "VideoToolbox",
    vaapi: "VAAPI",
  };

  const isPending = ({ state }: BatchItemStatus) => state === "pending" || state === "running";
  const finished = $derived(job.total - job.items.filter(isPending).length);
  const failures = $derived(job.items.filter(isProblem));
  const isWorking = $derived(job.running && !job.queued && !job.waiting_for);
  /// As far as it is known.
  const pace = $derived(
    [
      format(locale, "batch.run.running", { done: finished, total: job.total }),
      job.speed != null &&
        format(locale, "batch.run.speed", {
          speed: job.speed.toLocaleString(locale, { maximumSignificantDigits: 2 }),
        }),
      job.seconds_left != null &&
        format(locale, "batch.run.timeLeft", { time: formatTimeLeft(job.seconds_left) }),
    ]
      .filter(Boolean)
      .join(" · "),
  );
  /// Once it is over, what went wrong comes first.
  const items = $derived(
    job.running ? job.items : job.items.toSorted((a, b) => Number(isProblem(b)) - Number(isProblem(a))),
  );
  let copied = $state(false);

  function stateLabel(item: BatchItemStatus): string {
    if (item.state === "running" && isWorking) {
      return `${t(locale, "batch.run.stateRunning")} ${Math.round(item.progress * 100)}%`;
    }
    const state = isPending(item) ? "pending" : item.state;
    return t(locale, `batch.run.state${state[0].toUpperCase()}${state.slice(1)}`);
  }

  async function copyFailures() {
    try {
      const translated = failures.map((item) => ({ ...item, error: translate(locale, item.error ?? "") }));
      await navigator.clipboard.writeText(formatFailureReport(translated));
      copied = true;
      setTimeout(() => (copied = false), 1800);
    } catch (error) {
      onError(error);
    }
  }
</script>

<div class="job-details">
  {#if job.waiting_for && job.running}
    <p>{format(locale, "batch.run.folderAway", { path: job.waiting_for })}</p>
  {:else if isWorking}
    <p class="batch-pace">{pace}</p>
  {:else if !job.running}
    {#if unrecorded}<p>{t(locale, "jobs.unrecordedHint")}</p>{/if}
    {#if job.cancelled}<p>{t(locale, "batch.run.cancelledNotice")}</p>{/if}
    {#if job.kind !== "cut" && job.done > 0}
      <p class="batch-summary-savings">
        {#if job.bytes_before > 0 && job.bytes_after < job.bytes_before}
          {format(locale, "batch.run.savings", {
            before: formatSize(job.bytes_before),
            after: formatSize(job.bytes_after),
            percent: Math.round(100 - (job.bytes_after * 100) / job.bytes_before),
          })}
        {:else}
          {t(locale, "batch.run.noSavings")}
        {/if}
      </p>
    {/if}
  {/if}

  {#if failures.length > 0}
    <button type="button" class="ghost-btn small" onclick={copyFailures}>
      {t(locale, copied ? "batch.run.failuresCopied" : "batch.run.copyFailures")}
    </button>
  {/if}

  <ul class="batch-item-list">
    {#each items as item (item.id)}
      <li class="batch-item" data-state={item.state}>
        <span class="file" title={item.source_path}>{item.file_name}</span>
        <span class="state">{stateLabel(item)}</span>
        <span class="more">
          {#if isProblem(item)}
            <span class="why" title={item.error}>{problemOf(locale, item)}</span>
          {:else}
            {formatSize(item.size_before)}
            {#if item.size_after != null && item.state === "done"}→ {formatSize(item.size_after)}{/if}
            {#if item.encoder_backend}· {BACKENDS[item.encoder_backend]}{/if}
            {#if item.fallback_reason}
              <span title={item.fallback_reason}>· {t(locale, "batch.run.fallbackUsed")}</span>
            {/if}
          {/if}
        </span>
      </li>
    {/each}
  </ul>
</div>

<style>
  .job-details {
    display: grid;
    gap: 0.5rem;
    padding: 0.25rem 0.75rem 0.75rem;
    font-size: 0.8rem;
  }

  p {
    margin: 0;
    color: var(--muted);
    overflow-wrap: anywhere;
  }

  .batch-pace {
    font-variant-numeric: tabular-nums;
  }

  .batch-summary-savings {
    color: var(--success);
  }

  ul {
    display: grid;
    gap: 2px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 0 0.75rem;
    padding: 0.3rem 0.45rem;
    border-radius: 6px;
    background: var(--surface);
    /* Thousands of files are fine if only those on screen are drawn. */
    content-visibility: auto;
    contain-intrinsic-block-size: auto 40px;
  }

  .file {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .state {
    font-variant-numeric: tabular-nums;
  }

  .more {
    grid-column: 1 / -1;
    color: var(--muted);
    font-size: 0.74rem;
  }

  .why {
    overflow-wrap: anywhere;
  }

  [data-state="done"] .state {
    color: var(--success);
  }

  [data-state="failed"] :is(.state, .why) {
    color: var(--danger);
  }

  button {
    justify-self: start;
  }
</style>
