<script lang="ts">
  import { openPath } from "@tauri-apps/plugin-opener";
  import { format, t, type Locale } from "../i18n";
  import { formatFailureReport, formatSize, formatTimeLeft, savingsPercent } from "../batch";
  import type { BatchItemStatus, BatchJobStatus, VideoBackend } from "../types";

  let {
    locale,
    job,
    cancelling = false,
    onCancel,
    onRetry,
    onError = () => {},
  }: {
    locale: Locale;
    job: BatchJobStatus;
    cancelling?: boolean;
    /// Without it there is no button here.
    onCancel?: () => void;
    /// The same, for a job that waits for its disk.
    onRetry?: () => void;
    onError?: (message: string) => void;
  } = $props();

  async function openOutputFolder() {
    if (!job.output_dir) return;
    try {
      await openPath(job.output_dir);
    } catch (error) {
      onError(String(error));
    }
  }

  const finished = $derived(job.total - job.items.filter(isPending).length);
  const percent = $derived(Math.floor(job.progress * 100));
  const failures = $derived(job.items.filter(isProblem));
  /// Percentage, speed and time left, as far as they are known.
  const pace = $derived(
    [
      `${percent}%`,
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
  const savings = $derived(savingsPercent(job.bytes_before, job.bytes_after));
  let failuresCopied = $state(false);

  function isPending(item: BatchItemStatus): boolean {
    return item.state === "pending" || item.state === "running";
  }

  /// Skipping is a problem only when it was not by choice: another job had
  /// the file.
  function isProblem(item: BatchItemStatus): boolean {
    return item.state === "failed" || item.error === "jobs.fileInUse";
  }

  function stateLabel(item: BatchItemStatus): string {
    if (job.waiting_for && isPending(item)) return t(locale, "batch.run.statePending");
    return t(locale, `batch.run.state${item.state[0].toUpperCase()}${item.state.slice(1)}`);
  }

  function backendLabel(backend: VideoBackend): string {
    const names: Record<VideoBackend, string> = {
      software: "CPU",
      nvidia: "NVIDIA NVENC",
      intel: "Intel Quick Sync",
      amd: "AMD AMF",
      video_toolbox: "VideoToolbox",
      vaapi: "VAAPI",
    };
    return names[backend];
  }

  async function copyFailures() {
    try {
      await navigator.clipboard.writeText(formatFailureReport(
          failures.map((item) => ({ ...item, error: item.error && t(locale, item.error) })),
        ));
      failuresCopied = true;
      window.setTimeout(() => (failuresCopied = false), 1800);
    } catch (error) {
      onError(String(error));
    }
  }
</script>

<div class="batch-progress">
  <div
    class="progress-bar batch-progress-bar"
    role="progressbar"
    aria-label={t(locale, "batch.stepRun")}
    aria-valuenow={percent}
    aria-valuemin="0"
    aria-valuemax="100"
  >
    <div class="progress-fill" style={`width:${percent}%`}></div>
  </div>
  <div class="batch-progress-head">
    <span class="batch-pace">
      {#if job.running && job.waiting_for}
        {t(locale, "batch.queue.folderAway")}
      {:else if job.queued}
        {t(locale, "batch.run.queued")}
      {:else}
        {format(locale, "batch.run.running", { done: finished, total: job.total })}
        {#if job.running}· {pace}{/if}
      {/if}
    </span>
    {#if job.running && job.waiting_for && onRetry}
      <button type="button" class="ghost-btn" disabled={cancelling} onclick={onRetry}>
        {t(locale, "batch.queue.retry")}
      </button>
    {/if}
    {#if job.running && onCancel}
      <button type="button" class="ghost-btn" disabled={cancelling} onclick={onCancel}>
        {cancelling ? t(locale, "batch.run.cancelling") : t(locale, "batch.run.cancel")}
      </button>
    {/if}
  </div>

  {#if job.running && job.waiting_for}
    <p class="option-hint" role="status">
      {format(locale, "batch.run.folderAway", { path: job.waiting_for })}
    </p>
  {:else if job.running}
    <p class="option-hint">{t(locale, "batch.run.backgroundNotice")}</p>
  {:else}
    <div class="batch-summary">
      <p class="batch-summary-line">
        {format(locale, "batch.run.summary", {
          done: job.done,
          skipped: job.skipped,
          failed: job.failed,
        })}
      </p>
      <p class="batch-summary-savings" hidden={job.kind === "cut"}>
        {#if job.bytes_before > 0 && job.bytes_after < job.bytes_before}
          {format(locale, "batch.run.savings", {
            before: formatSize(job.bytes_before),
            after: formatSize(job.bytes_after),
            percent: savings,
          })}
        {:else}
          {t(locale, "batch.run.noSavings")}
        {/if}
      </p>
      {#if job.cancelled}
        <p class="option-hint">{t(locale, "batch.run.cancelledNotice")}</p>
      {/if}
      {#if job.output_dir}
        <button
          type="button"
          class="ghost-btn"
          onclick={() => void openOutputFolder()}
        >
          {t(locale, "batch.run.openOutput")}
        </button>
      {/if}
    </div>
  {/if}

  <ul class="batch-item-list">
    {#each job.items as item (item.id)}
      <li class="batch-item" data-state={item.state}>
        <span class="batch-item-name" title={item.source_path}>{item.file_name}</span>
        <span class="batch-item-state">
          {#if item.state === "running" && !job.waiting_for}
            {stateLabel(item)} {Math.round(item.progress * 100)}%
          {:else}
            {stateLabel(item)}
          {/if}
          {#if item.encoder_backend}
            · {backendLabel(item.encoder_backend)}
          {/if}
          {#if item.fallback_reason}
            <span title={item.fallback_reason}> · {t(locale, "batch.run.fallbackUsed")}</span>
          {/if}
        </span>
        <span class="batch-item-size">
          {#if item.size_after != null && item.state === "done"}
            {formatSize(item.size_before)} → {formatSize(item.size_after)}
          {:else}
            {formatSize(item.size_before)}
          {/if}
        </span>
      </li>
    {/each}
  </ul>

  {#if failures.length > 0}
    <details class="batch-failures">
      <summary>{t(locale, "batch.run.failures")} ({failures.length})</summary>
      <button type="button" class="ghost-btn" onclick={() => void copyFailures()}>
        {t(locale, failuresCopied ? "batch.run.failuresCopied" : "batch.run.copyFailures")}
      </button>
      <ul>
        {#each failures as item (item.id)}
          <li><strong>{item.file_name}</strong> — {t(locale, item.error ?? "")}</li>
        {/each}
      </ul>
    </details>
  {/if}
</div>
