<script lang="ts">
  import { revealItemInDir } from "@tauri-apps/plugin-opener";

  import { format, t, translate, type Locale } from "$lib/i18n";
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
  const item = $derived(exporting.item);
  const percent = $derived(Math.floor((item?.progress ?? 0) * 100));
  const output = $derived(item?.state === "done" ? (item.output_path ?? null) : null);

  const text = $derived.by(() => {
    if (!job || !item) return "";
    if (job.running) {
      if (job.waiting_for) return format(locale, "batch.run.folderAway", { path: job.waiting_for });
      return item.state === "pending"
        ? t(locale, "editor.queued")
        : format(locale, "editor.exporting", { percent });
    }
    if (output) return format(locale, "editor.done", { name: output.split(/[\\/]/).pop() ?? "" });
    if (item.state === "cancelled") return t(locale, "editor.cancelled");
    return item.error ? translate(locale, item.error) : t(locale, "editor.failed");
  });
  const refused = $derived(!job?.running && item?.error === "action.trimUnreliable");
</script>

{#if job && item}
  <div class="export-status" role="status">
    <p>{text}</p>
    {#each item.notes as note (note)}
      <p class="note">{t(locale, note)}</p>
    {/each}
    {#if job.running && item.state !== "pending"}
      <progress max="100" value={percent} aria-label={t(locale, "editor.exportTitle")}></progress>
    {/if}
    <div class="actions">
      {#if job.running}
        <button type="button" class="ghost-btn" onclick={exporting.cancel}>
          {t(locale, "common.cancel")}
        </button>
      {:else}
        {#if output}
          <button
            type="button"
            class="ghost-btn"
            onclick={() => revealItemInDir(output).catch(onError)}
          >
            {t(locale, "editor.showInFolder")}
          </button>
        {:else if refused}
          <button type="button" class="primary-btn" onclick={exporting.retryExact}>
            {t(locale, "editor.useExact")}
          </button>
        {/if}
        <button type="button" class="ghost-btn" onclick={exporting.dismiss}>
          {t(locale, "common.close")}
        </button>
      {/if}
    </div>
  </div>
{/if}

<style>
  .export-status {
    flex: none;
    display: grid;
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
