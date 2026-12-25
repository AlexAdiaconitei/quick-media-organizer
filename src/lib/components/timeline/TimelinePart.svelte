<script lang="ts">
  import type { TimelineEditor } from "$lib/editor/editor.svelte";
  import { edgeLimits, type Edge, type Segment } from "$lib/editor/segments";
  import { formatClock, formatPrecise } from "$lib/editor/time";
  import { format, type Locale } from "$lib/i18n";

  let {
    locale,
    editor,
    segment,
    number,
    left,
    width,
    onReveal,
  }: {
    locale: Locale;
    editor: TimelineEditor;
    segment: Segment;
    number: number;
    /// Pixels, already kept close to the visible area.
    left: number;
    width: number;
    /// Something in here got the focus and has to be on screen.
    onReveal: (ms: number) => void;
  } = $props();

  const MIN_LABEL_PX = 110;

  const selected = $derived(segment.id === editor.selected?.id);

  /// Runs before the timeline's own keys, where the arrows move the playhead.
  function handleKeydown(event: KeyboardEvent, edge: Edge) {
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    const step = event.shiftKey ? Math.round(editor.fps) : 1;
    const limits = edgeLimits(editor.segments, segment.id, edge, editor.durationMs);
    if (event.key === "ArrowLeft" || event.key === "ArrowDown") {
      editor.nudgeEdge(segment.id, edge, -step);
    } else if (event.key === "ArrowRight" || event.key === "ArrowUp") {
      editor.nudgeEdge(segment.id, edge, step);
    } else if (event.key === "Home" && limits) {
      editor.setEdge(segment.id, edge, limits.startMs);
    } else if (event.key === "End" && limits) {
      editor.setEdge(segment.id, edge, limits.endMs);
    } else {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
  }
</script>

{#snippet handle(edge: Edge)}
  {@const ms = edge === "start" ? segment.startMs : segment.endMs}
  {@const limits = edgeLimits(editor.segments, segment.id, edge, editor.durationMs)}
  <!-- Tab only stops at the edges of the selected part: with 50 parts, going
       through all of them would take 150 presses. -->
  <div
    class={["handle", edge]}
    role="slider"
    tabindex={selected ? 0 : -1}
    data-edge={edge}
    data-id={segment.id}
    aria-label={format(locale, edge === "start" ? "timeline.partStart" : "timeline.partEnd", { number })}
    aria-orientation="horizontal"
    aria-valuemin={limits?.startMs}
    aria-valuemax={limits?.endMs}
    aria-valuenow={ms}
    aria-valuetext={formatPrecise(ms)}
    onkeydown={(event) => handleKeydown(event, edge)}
    onfocus={() => onReveal(ms)}
    onblur={() => editor.finishNudge()}
  ></div>
{/snippet}

<div
  class={["part", { selected }]}
  style:left="{left}px"
  style:width="{width}px"
  style:--handle="{Math.max(3, Math.min(12, width / 4))}px"
  style:--label="{Math.max(18, 8 - left)}px"
>
  <button
    type="button"
    class="part-body"
    aria-pressed={selected}
    aria-label={format(locale, "timeline.partRange", {
      number,
      start: formatClock(segment.startMs),
      end: formatClock(segment.endMs),
    })}
    onfocus={() => onReveal(segment.startMs)}
    onclick={() => editor.select(segment.id)}
  >
    {#if width > MIN_LABEL_PX}
      <span>{segment.name ?? formatClock(segment.endMs - segment.startMs)}</span>
    {/if}
  </button>
  {@render handle("start")}
  {@render handle("end")}
</div>

<style>
  .part {
    position: absolute;
    inset-block: 0;
    border-radius: 5px;
    background: var(--part, #3a3835);
    box-shadow: inset 0 0 0 1px #5a5651;
    overflow: clip;
  }

  .part.selected {
    background: var(--part-selected, #57534d);
    box-shadow: inset 0 0 0 2px var(--accent-strong);
  }

  .part-body {
    position: absolute;
    inset: 0;
    padding: 0 16px 0 var(--label);
    border: 0;
    background: none;
    color: var(--text);
    text-shadow: var(--part-label-shadow, none);
    font-size: 0.75rem;
    font-variant-numeric: tabular-nums;
    text-align: left;
    white-space: nowrap;
    overflow: hidden;
    cursor: pointer;
  }

  .handle {
    position: absolute;
    inset-block: 0;
    width: var(--handle);
    background: var(--muted);
    cursor: ew-resize;
  }

  .handle.start {
    left: 0;
  }

  .handle.end {
    right: 0;
  }

  .handle:hover,
  .selected .handle {
    background: var(--accent);
  }

  /* Also after a drag: it tells where the arrows will act. */
  .handle:focus {
    outline: none;
    background: var(--accent-strong);
    box-shadow: 0 0 0 2px var(--bg), 0 0 0 4px var(--accent-strong);
  }

  .part-body:focus-visible {
    outline: 2px solid var(--accent-strong);
    outline-offset: -3px;
  }
</style>
