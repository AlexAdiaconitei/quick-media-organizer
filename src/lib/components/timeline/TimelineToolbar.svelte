<script lang="ts">
  import type { ClipEditor } from "$lib/editor/clipEditor.svelte";
  import type { TimelineEditor } from "$lib/editor/editor.svelte";
  import { formatClock } from "$lib/editor/time";
  import { format, t, type Locale } from "$lib/i18n";
  import { modLabel } from "$lib/shortcuts";

  import TimeField from "./TimeField.svelte";

  let {
    locale,
    editor,
    clips = null,
    summary = true,
    onDone,
  }: {
    locale: Locale;
    editor: TimelineEditor;
    /// Edited instead of the parts, if there are.
    clips?: ClipEditor | null;
    summary?: boolean;
    onDone: () => void;
  } = $props();

  const ZOOM_STEP = 2;

  const edited = $derived(clips ?? editor);
  const ranges = $derived(clips?.list ?? editor.segments);
  const selectedNumber = $derived(edited.selected ? ranges.indexOf(edited.selected) + 1 : 0);
  const keptMs = $derived(
    editor.segments.reduce((sum, segment) => sum + segment.endMs - segment.startMs, 0),
  );
  /// The same button gives back what is removed, when there is nothing to take.
  const restores = $derived(!editor.canRemove && editor.canRestore);

  /// A click must not take the keyboard away from the timeline: the next space
  /// would press the button again instead of playing.
  const keepFocus = (event: MouseEvent) => event.preventDefault();
</script>

{#snippet tool(key: string, shortcut: string, disabled: boolean, onclick: () => void, text?: string)}
  <button
    type="button"
    class="tool"
    {disabled}
    title={shortcut ? `${t(locale, key)} (${shortcut})` : t(locale, key)}
    aria-label={t(locale, key)}
    onmousedown={keepFocus}
    {onclick}
  >
    {text ?? t(locale, key)}
  </button>
{/snippet}

<div class="toolbar" role="toolbar" aria-label={t(locale, "timeline.tools")}>
  <div class="group">
    {#if editor.rate === 0}
      {@render tool("timeline.play", "Space", false, () => editor.togglePlay())}
    {:else}
      {@render tool("timeline.pause", "Space", false, () => editor.togglePlay())}
    {/if}
    <TimeField
      {locale}
      label={t(locale, "timeline.time")}
      value={editor.playheadMs}
      onCommit={(ms) => editor.seek(ms)}
      {onDone}
    />
    <span class="total">/ {formatClock(editor.durationMs)}</span>
  </div>

  <div class="group">
    {@render tool("timeline.markIn", "I", false, () => editor.markIn())}
    {@render tool("timeline.markOut", "O", false, () => editor.markOut())}
    {#if clips}
      {@render tool("clips.add", "C", !clips.canAdd, () => clips.add())}
      {@render tool("clips.duplicate", modLabel("D"), !clips.selected, () => clips.duplicate())}
      {@render tool("clips.remove", "Del", !clips.selected, () => clips.remove())}
    {:else if restores}
      {@render tool("timeline.restore", "", false, () => editor.restore())}
    {:else}
      {@render tool("timeline.remove", "Del", !editor.canRemove, () => editor.remove())}
    {/if}
    {#if !clips}
      {@render tool("timeline.split", "S", !editor.canSplit, () => editor.split())}
      {@render tool("timeline.join", "", !editor.canJoin, () => editor.join())}
    {/if}
  </div>

  <div class="group">
    {@render tool("timeline.undo", modLabel("Z"), !edited.canUndo, () => edited.undo())}
    {@render tool("timeline.redo", modLabel("Shift+Z"), !edited.canRedo, () => edited.redo())}
  </div>
</div>

<div class="details">
  {#if editor.marked}
    <span>
      {format(locale, "timeline.marked", {
        start: formatClock(editor.marked.startMs),
        end: formatClock(editor.marked.endMs),
        duration: formatClock(editor.marked.endMs - editor.marked.startMs),
      })}
    </span>
  {:else if edited.selected}
    {@const { id, startMs, endMs } = edited.selected}
    <strong>{format(locale, clips ? "clips.clip" : "timeline.part", { number: selectedNumber })}</strong>
    {#key id}
      <TimeField
        {locale}
        showLabel
        label={t(locale, "timeline.start")}
        value={startMs}
        onCommit={(ms) => edited.setEdge(id, "start", ms)}
        {onDone}
      />
      <TimeField
        {locale}
        showLabel
        label={t(locale, "timeline.end")}
        value={endMs}
        onCommit={(ms) => edited.setEdge(id, "end", ms)}
        {onDone}
      />
    {/key}
  {:else}
    <span>{t(locale, clips ? "clips.hint" : "timeline.hint")}</span>
  {/if}
  <div class="end">
    {#if summary}
      <span>
        {format(locale, editor.segments.length === 1 ? "timeline.onePart" : "timeline.parts", {
          count: editor.segments.length,
          duration: formatClock(keptMs),
        })}
      </span>
    {/if}
    <div class="group">
      <button
        type="button"
        class="tool"
        aria-pressed={editor.snapping}
        title={t(locale, "timeline.snapHint")}
        onmousedown={keepFocus}
        onclick={() => (editor.snapping = !editor.snapping)}
      >
        {t(locale, "timeline.snap")}
      </button>
      {@render tool("timeline.zoomOut", "", false, () => editor.zoom(ZOOM_STEP), "−")}
      {@render tool("timeline.zoomIn", "", false, () => editor.zoom(1 / ZOOM_STEP), "+")}
      {@render tool("timeline.fit", "", false, () => editor.fit())}
    </div>
  </div>
</div>

<style>
  .toolbar,
  .group,
  .details {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
  }

  .toolbar {
    gap: 0.5rem 0.6rem;
  }

  .group {
    gap: 0.35rem;
  }

  .tool {
    min-width: 30px;
    min-height: 30px;
    padding: 0.25rem 0.65rem;
    border: 1px solid var(--border-strong);
    border-radius: 8px;
    background: var(--surface);
    color: var(--text);
    font-size: 0.8rem;
  }

  .tool:hover:not(:disabled) {
    background: var(--surface-hover);
  }

  .tool:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }

  .tool[aria-pressed="true"] {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--bg);
  }

  .total,
  .details {
    color: var(--muted);
    font-size: 0.8rem;
    font-variant-numeric: tabular-nums;
  }

  .details {
    gap: 0.35rem 0.8rem;
    min-height: 32px;
  }

  .details strong {
    color: var(--text);
  }

  .end {
    display: flex;
    align-items: center;
    gap: 0.8rem;
    margin-left: auto;
  }
</style>
