<script lang="ts">
  import { revealItemInDir } from "@tauri-apps/plugin-opener";

  import { format, t, translate, type Locale } from "$lib/i18n";
  import type { BatchItemStatus } from "$lib/types";
  import type { VideoExport } from "$lib/state/videoExport.svelte";

  let {
    locale,
    exporting,
    onError,
  }: {
    locale: Locale;
    exporting: VideoExport;
    onError: (error: unknown) => void;
  } = $props();

  const job = $derived(exporting.job);
  const items = $derived(exporting.items);
  const item = $derived(exporting.item);
  /// Clips have a line each.
  const several = $derived(items.length > 1);
  const isWorking = $derived(!!job?.running && item?.state !== "pending");
  const percentOf = (progress: number) => Math.floor(progress * 100);
  const percent = $derived(percentOf(item?.progress ?? 0));
  const done = $derived(items.filter(({ state }) => state === "done"));
  const left = $derived(items.length - done.length);
  const output = $derived(done[0]?.output_path ?? null);
  const notes = $derived([...new Set(items.flatMap((each) => each.notes))]);
  const refused = $derived(
    !job?.running && items.some(({ error }) => error === "action.trimUnreliable"),
  );

  const nameOf = (path: string) => path.split(/[\\/]/).pop() ?? "";

  const text = $derived.by(() => {
    if (!job || !item) return "";
    if (job.waiting_for && job.running) {
      return format(locale, "batch.run.folderAway", { path: job.waiting_for });
    }
    if (several) {
      const counts = { done: done.length, count: items.length };
      if (job.running) return format(locale, "clips.progress", counts);
      const cancelled = items.some(({ state }) => state === "cancelled");
      return format(locale, cancelled ? "clips.cancelled" : "clips.finished", counts);
    }
    if (job.running) {
      return item.state === "pending"
        ? t(locale, "editor.queued")
        : format(locale, "editor.exporting", { percent });
    }
    if (output) return format(locale, "editor.done", { name: nameOf(output) });
    if (item.state === "cancelled") return t(locale, "editor.cancelled");
    return item.error ? translate(locale, item.error) : t(locale, "editor.failed");
  });

  const retryText = $derived.by(() => {
    if (!several) return t(locale, "clips.retry");
    return left === 1 ? t(locale, "clips.retryOne") : format(locale, "clips.retrySome", { count: left });
  });

  function stateOf({ state, progress, error }: BatchItemStatus): string {
    if (state === "pending") return t(locale, "clips.waiting");
    if (state === "running") return `${percentOf(progress)} %`;
    if (state === "done") return t(locale, "clips.done");
    if (state === "cancelled") return t(locale, "clips.stopped");
    return error ? translate(locale, error) : t(locale, "editor.failed");
  }
</script>

{#if job && item}
  <div class="export-status">
    <p role="status">{text}</p>
    {#if several}
      <!-- It scrolls, so the keyboard has to get to it. -->
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <ul tabindex="0" aria-label={t(locale, "clips.list")}>
        {#each items as each (each.id)}
          <li class={{ failed: each.state === "failed" }}>
            <span class="clip-name">
              {each.output_path && each.state === "done" ? nameOf(each.output_path) : each.file_name}
            </span>
            <span class="state">{stateOf(each)}</span>
            {#if each.state === "running"}
              <progress max="100" value={percentOf(each.progress)} aria-label={each.file_name}>
              </progress>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
    {#each notes as note (note)}
      <p class="note">{t(locale, note)}</p>
    {/each}
    {#if isWorking && !several}
      <progress max="100" value={percent} aria-label={t(locale, "editor.exportTitle")}></progress>
    {/if}
    <div class="actions">
      {#if job.running}
        <button type="button" class="ghost-btn" onclick={exporting.cancel}>
          {t(locale, "common.cancel")}
        </button>
      {:else}
        {#if refused}
          <button type="button" class="primary-btn" onclick={exporting.retryExact}>
            {t(locale, several && left > 1 ? "clips.retryExact" : "editor.useExact")}
          </button>
        {:else if left > 0 && exporting.canRetry}
          <button type="button" class="primary-btn" onclick={() => exporting.retry()}>
            {retryText}
          </button>
        {/if}
        {#if output}
          <button
            type="button"
            class="ghost-btn"
            onclick={() => revealItemInDir(output).catch(onError)}
          >
            {t(locale, "editor.showInFolder")}
          </button>
        {/if}
        <button type="button" class="ghost-btn" onclick={exporting.dismiss}>
          {t(locale, "common.close")}
        </button>
      {/if}
    </div>
    {#if exporting.error && !exporting.open}
      <p class="problem" role="alert">{translate(locale, exporting.error)}</p>
    {/if}
  </div>
{/if}

<style>
  .export-status {
    flex: 0 1 auto;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
    padding: 0.7rem 0.75rem;
    border-top: 1px solid var(--border-strong);
    background: var(--surface);
    font-size: 0.82rem;
  }

  p {
    margin: 0;
    overflow-wrap: anywhere;
  }

  .note {
    color: var(--muted);
  }

  p,
  .actions,
  progress {
    flex: none;
  }

  /* What gives way in a low window, never the buttons. */
  ul {
    display: grid;
    align-content: start;
    gap: 0.3rem;
    min-height: 2.5rem;
    max-height: 9.5rem;
    margin: 0;
    padding: 0;
    overflow-y: auto;
    list-style: none;
    font-variant-numeric: tabular-nums;
  }

  li {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 0.15rem 0.6rem;
  }

  li progress {
    grid-column: 1 / -1;
  }

  .clip-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .state {
    color: var(--muted);
  }

  /* The reason is a whole sentence. */
  .failed .state {
    grid-column: 1 / -1;
    color: var(--danger);
  }

  .problem {
    color: var(--danger);
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem;
  }

  .actions button {
    padding: 0.35rem 0.8rem;
    font-size: 0.8rem;
  }

  progress {
    width: 100%;
    height: 6px;
    border: 0;
    border-radius: 999px;
    overflow: hidden;
    background: var(--surface-hover);
  }

  progress::-webkit-progress-bar {
    background: var(--surface-hover);
  }

  progress::-webkit-progress-value {
    background: var(--accent);
  }
</style>
