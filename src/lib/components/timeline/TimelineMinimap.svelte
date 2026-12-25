<script lang="ts">
  import type { TimelineEditor } from "$lib/editor/editor.svelte";
  import type { Segment } from "$lib/editor/segments";

  let {
    editor,
    ranges = editor.segments,
  }: {
    editor: TimelineEditor;
    /// What to show: the parts, unless told otherwise.
    ranges?: readonly Segment[];
  } = $props();

  let widthPx = $state(0);
  /// Where inside the window it was grabbed, in milliseconds from its centre.
  let grabMs: number | null = null;

  const percent = (ms: number) => `${(ms / editor.durationMs) * 100}%`;

  function timeAt(event: PointerEvent): number {
    const { left } = (event.currentTarget as HTMLElement).getBoundingClientRect();
    return ((event.clientX - left) / Math.max(1, widthPx)) * editor.durationMs;
  }

  function handleDown(event: PointerEvent) {
    if (event.button !== 0) return;
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    const ms = timeAt(event);
    const { startMs, spanMs } = editor.view;
    const inside = ms >= startMs && ms <= startMs + spanMs;
    grabMs = inside ? ms - (startMs + spanMs / 2) : 0;
    if (!inside) editor.centerOn(ms);
  }

  function handleMove(event: PointerEvent) {
    if (grabMs !== null) editor.centerOn(timeAt(event) - grabMs);
  }

  function handleUp() {
    grabMs = null;
  }
</script>

<!-- A shortcut for the pointer. The keyboard moves the view through the
     playhead and the zoom buttons, so there is nothing here to announce. -->
<div
  class="minimap"
  aria-hidden="true"
  bind:clientWidth={widthPx}
  onpointerdown={handleDown}
  onpointermove={handleMove}
  onpointerup={handleUp}
  onpointercancel={handleUp}
>
  {#each ranges as segment (segment.id)}
    <div
      class="minimap-part"
      style:left={percent(segment.startMs)}
      style:width={percent(segment.endMs - segment.startMs)}
    ></div>
  {/each}
  <div class="minimap-playhead" style:left={percent(editor.playheadMs)}></div>
  <div
    class="minimap-window"
    style:left={percent(editor.view.startMs)}
    style:width={percent(editor.view.spanMs)}
  ></div>
</div>

<style>
  .minimap {
    position: relative;
    height: 24px;
    border-radius: var(--radius-sm);
    background: var(--surface);
    overflow: clip;
    touch-action: none;
    cursor: grab;
  }

  .minimap:active {
    cursor: grabbing;
  }

  .minimap-part {
    position: absolute;
    inset-block: 8px;
    min-width: 1px;
    background: var(--muted);
  }

  .minimap-playhead {
    position: absolute;
    inset-block: 0;
    width: 1px;
    background: var(--danger);
  }

  .minimap-window {
    position: absolute;
    inset-block: 0;
    min-width: 6px;
    border: 1px solid var(--accent);
    border-radius: var(--radius-sm);
    background: var(--accent-soft);
  }
</style>
