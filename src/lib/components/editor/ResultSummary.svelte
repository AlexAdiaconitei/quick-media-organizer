<script lang="ts">
  import { formatSize } from "$lib/batch";
  import { duration, joinTouching } from "$lib/editor/fastCut";
  import { formatClock } from "$lib/editor/time";
  import { format, t, type Locale } from "$lib/i18n";
  import type { VideoEditing } from "$lib/state/videoEditing.svelte";

  let { locale, editing }: { locale: Locale; editing: VideoEditing } = $props();

  const originalMs = $derived(editing.timeline?.durationMs ?? 0);
  const pieces = $derived(joinTouching(editing.parts));
  const count = $derived(editing.parts.length);
  const share = (ms: number) => `${(ms / Math.max(1, originalMs)) * 100}%`;
</script>

<dl>
  <dt>{t(locale, "editor.original")}</dt>
  <dd class="bar"><span class="whole"></span></dd>
  <dd class="figures">
    <strong>{formatClock(originalMs)}</strong>
    <span>{formatSize(editing.media?.size_bytes ?? 0)}</span>
  </dd>

  <dt>{t(locale, "editor.result")}</dt>
  <dd class="bar" aria-hidden="true">
    <!-- The pieces side by side, as they will play. -->
    {#each pieces as piece (piece.startMs)}
      <span style:width={share(duration([piece]))}></span>
    {/each}
  </dd>
  <dd class="figures">
    <strong class="final">{formatClock(editing.finalMs)}</strong>
    <span>
      {editing.finalBytes === null
        ? t(locale, "editor.sizeUnknown")
        : format(locale, "editor.about", { size: formatSize(editing.finalBytes) })},
      {count === 1
        ? t(locale, "editor.onePart")
        : format(locale, "editor.partCount", { count })}
    </span>
  </dd>
</dl>

<style>
  dl {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 4px 12px;
    margin: 0;
    padding: 12px 12px;
    border-bottom: 1px solid var(--border);
    font-size: var(--size-sm);
    font-variant-numeric: tabular-nums;
  }

  dt {
    grid-row: span 2;
    color: var(--muted);
  }

  dd {
    grid-column: 2;
    margin: 0;
  }

  .bar {
    display: flex;
    gap: 2px;
    height: 6px;
    margin-top: 6px;
  }

  .bar span {
    min-width: 2px;
    border-radius: 2px;
    background: var(--accent);
  }

  .bar .whole {
    width: 100%;
    background: var(--border-strong);
  }

  .figures {
    display: flex;
    justify-content: space-between;
    gap: 8px;
    color: var(--muted);
  }

  .figures strong {
    color: var(--text);
  }
</style>
