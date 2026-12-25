<script lang="ts">
  import type { RangeEditor } from "$lib/editor/editor.svelte";
  import type { Edge, Segment } from "$lib/editor/segments";
  import { formatClock, formatPrecise } from "$lib/editor/time";
  import { format, type Locale } from "$lib/i18n";

  let {
    locale,
    editor,
    segment,
    number,
    noun = "timeline.part",
    label,
    left,
    width,
    lane = 0,
    lanes,
    onReveal,
  }: {
    locale: Locale;
    editor: RangeEditor;
    segment: Segment;
    number: number;
    /// Start of the keys of its texts.
    noun?: "timeline.part" | "clips.clip";
    /// How long it lasts, unless told otherwise.
    label?: string;
    /// Pixels, already kept close to the visible area.
    left: number;
    width: number;
    /// Its row, for those that can overlap.
    lane?: number;
    lanes?: number;
    /// Something in here got the focus and has to be on screen.
    onReveal: (ms: number) => void;
  } = $props();

  const MIN_LABEL_PX = 110;
  /// Room for the number alone, which finds it on the list.
  const MIN_NUMBER_PX = 36;

  /// What is written on it, if there is room.
  const text = $derived.by(() => {
    if (width > MIN_LABEL_PX) return label ?? formatClock(segment.endMs - segment.startMs);
    return lanes && width > MIN_NUMBER_PX ? String(number) : "";
  });
  const range = $derived(
    format(locale, `${noun}Range`, {
      number,
      start: formatClock(segment.startMs),
      end: formatClock(segment.endMs),
    }),
  );

  const selected = $derived(segment.id === editor.selected?.id);

  /// Runs before the timeline's own keys, where the arrows move the playhead.
  function handleKeydown(event: KeyboardEvent, edge: Edge) {
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    const step = event.shiftKey ? Math.round(editor.fps) : 1;
    const limits = editor.limits(segment.id, edge);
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
  {@const limits = editor.limits(segment.id, edge)}
  <!-- Tab only stops at the edges of the selected part: with 50 parts, going
       through all of them would take 150 presses. -->
  <div
    class={["handle", edge]}
    role="slider"
    tabindex={selected ? 0 : -1}
    data-edge={edge}
    data-id={segment.id}
    aria-label={format(locale, edge === "start" ? `${noun}Start` : `${noun}End`, { number })}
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
  data-id={segment.id}
  style:top="{(lane / (lanes ?? 1)) * 100}%"
  style:height="{100 / (lanes ?? 1)}%"
  style:left="{left}px"
  style:width="{width}px"
  style:--handle="{Math.max(3, Math.min(12, width / 4))}px"
  style:--label="{Math.max(18, 8 - left)}px"
>
  <button
    type="button"
    class="part-body"
    aria-pressed={selected}
    aria-label={[range, text].filter(Boolean).join(", ")}
    onfocus={() => onReveal(segment.startMs)}
    onclick={() => editor.select(segment.id)}
  >
    {#if text}<span>{text}</span>{/if}
  </button>
  {@render handle("start")}
  {@render handle("end")}
</div>

<style>
  .part {
    position: absolute;
    border-radius: var(--radius-sm);
    background: var(--part, var(--part-rest));
    box-shadow: inset 0 0 0 1px var(--control-line);
    overflow: clip;
  }

  .part.selected {
    background: var(--part-selected, var(--part-chosen));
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
    font-size: var(--size-xs);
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
