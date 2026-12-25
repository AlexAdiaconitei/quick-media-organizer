<script lang="ts">
  import type { ClipEditor } from "$lib/editor/clipEditor.svelte";
  import type { TimelineEditor } from "$lib/editor/editor.svelte";
  import { formatClock } from "$lib/editor/time";
  import { format, t, type Locale } from "$lib/i18n";
  import { modLabel } from "$lib/shortcuts";

  import Icon from "../Icon.svelte";
  import type { IconName } from "../icons";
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

  const playing = $derived(editor.rate !== 0);
  const playLabel = $derived(t(locale, playing ? "timeline.pause" : "timeline.play"));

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

{#snippet tool(key: string, icon: IconName, shortcut: string, disabled: boolean, onclick: () => void)}
  <button
    type="button"
    class="tool"
    {disabled}
    title={shortcut ? `${t(locale, key)} (${shortcut})` : t(locale, key)}
    aria-label={t(locale, key)}
    onmousedown={keepFocus}
    {onclick}
  >
    <Icon name={icon} />
  </button>
{/snippet}

<div class="toolbar" role="toolbar" aria-label={t(locale, "timeline.tools")}>
  <div class="group">
    <button
      type="button"
      class="tool"
      title="{playLabel} (Space)"
      aria-label={playLabel}
      onmousedown={keepFocus}
      onclick={() => editor.togglePlay()}
    >
      <span class={["swap", { on: playing }]}><Icon name="play" /><Icon name="pause" /></span>
    </button>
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
    {@render tool("timeline.markIn", "markIn", "I", false, () => editor.markIn())}
    {@render tool("timeline.markOut", "markOut", "O", false, () => editor.markOut())}
    {#if clips}
      {@render tool("clips.add", "plus", "C", !clips.canAdd, () => clips.add())}
      {@render tool("clips.duplicate", "copy", modLabel("D"), !clips.selected, () => clips.duplicate())}
      {@render tool("clips.remove", "trash", "Del", !clips.selected, () => clips.remove())}
    {:else if restores}
      {@render tool("timeline.restore", "restore", "", false, () => editor.restore())}
    {:else}
      {@render tool("timeline.remove", "trash", "Del", !editor.canRemove, () => editor.remove())}
    {/if}
    {#if !clips}
      {@render tool("timeline.split", "split", "S", !editor.canSplit, () => editor.split())}
      {@render tool("timeline.join", "join", "", !editor.canJoin, () => editor.join())}
    {/if}
  </div>

  <div class="group">
    {@render tool("timeline.undo", "undo", modLabel("Z"), !edited.canUndo, () => edited.undo())}
    {@render tool("timeline.redo", "redo", modLabel("Shift+Z"), !edited.canRedo, () => edited.redo())}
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
        aria-label={t(locale, "timeline.snap")}
        title="{t(locale, 'timeline.snap')}: {t(locale, 'timeline.snapHint')}"
        onmousedown={keepFocus}
        onclick={() => (editor.snapping = !editor.snapping)}
      >
        <Icon name="magnet" />
      </button>
      {@render tool("timeline.zoomOut", "zoomOut", "", false, () => editor.zoom(ZOOM_STEP))}
      {@render tool("timeline.zoomIn", "zoomIn", "", false, () => editor.zoom(1 / ZOOM_STEP))}
      {@render tool("timeline.fit", "fit", "", false, () => editor.fit())}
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
    gap: 8px 20px;
  }

  .group {
    gap: 6px;
  }

  .tool {
    display: grid;
    place-items: center;
    width: var(--control-h);
    height: var(--control-h-sm);
    padding: 0;
    border: 0;
    border-radius: var(--radius);
    background: var(--surface);
    color: var(--text);
    transition:
      background-color var(--fast),
      transform var(--fast);
  }

  .tool:active:not(:disabled) {
    transform: scale(0.95);
  }

  .tool:hover:not(:disabled) {
    background: var(--surface-hover);
  }

  .tool:disabled {
    background: transparent;
    color: var(--muted);
    box-shadow: inset 0 0 0 1px var(--border);
  }

  .tool[aria-pressed="true"] {
    background: var(--accent);
    color: var(--ink);
  }

  .total,
  .details {
    color: var(--muted);
    font-size: var(--size-sm);
    font-variant-numeric: tabular-nums;
  }

  .details {
    gap: 6px 12px;
    min-height: 32px;
  }

  .details strong {
    color: var(--text);
  }

  .end {
    display: flex;
    align-items: center;
    gap: 12px;
    margin-left: auto;
  }
</style>
