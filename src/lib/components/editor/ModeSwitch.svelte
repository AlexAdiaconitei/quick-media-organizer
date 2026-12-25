<script lang="ts">
  import { t, type Locale } from "$lib/i18n";
  import type { VideoEditing } from "$lib/state/videoEditing.svelte";
  import type { EditMode } from "$lib/types";

  let { locale, editing }: { locale: Locale; editing: VideoEditing } = $props();

  const MODES: { value: EditMode; label: string }[] = [
    { value: "parts", label: "clips.partsMode" },
    { value: "clips", label: "clips.clipsMode" },
  ];

  const clipCount = $derived(editing.clips?.list.length ?? 0);
</script>

<div class="modes" role="group" aria-label={t(locale, "clips.mode")}>
  {#each MODES as { value, label } (value)}
    <!-- A click must not take the keyboard away from the editor. -->
    <button
      type="button"
      aria-pressed={editing.mode === value}
      onmousedown={(event) => event.preventDefault()}
      onclick={() => editing.setMode(value)}
    >
      {t(locale, label)}
      {#if value === "clips" && clipCount > 0}<span class="count">{clipCount}</span>{/if}
    </button>
  {/each}
</div>

<style>
  .modes {
    flex: none;
    display: grid;
    grid-template-columns: 1fr 1fr;
    border-bottom: 1px solid var(--border);
  }

  button {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 0.4rem;
    min-height: 34px;
    padding: 0.3rem 0.5rem;
    border: 0;
    border-bottom: 2px solid transparent;
    background: transparent;
    color: var(--muted);
    font-size: 0.82rem;
  }

  button:hover {
    background: var(--surface-hover);
    color: var(--text);
  }

  button[aria-pressed="true"] {
    border-bottom-color: var(--accent);
    color: var(--text);
    font-weight: 600;
  }

  button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -3px;
  }

  .count {
    padding: 0 0.4rem;
    border-radius: 999px;
    background: var(--surface-hover);
    color: var(--text);
    font-size: 0.72rem;
    font-variant-numeric: tabular-nums;
  }
</style>
