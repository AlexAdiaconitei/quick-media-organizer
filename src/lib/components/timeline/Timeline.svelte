<script lang="ts">
  import type { ClipEditor } from "$lib/editor/clipEditor.svelte";
  import { clipLanes } from "$lib/editor/clips";
  import type { TimelineEditor } from "$lib/editor/editor.svelte";
  import { TimelineDrag } from "$lib/editor/drag";
  import { pxToTime, rulerTicks, timeToPx } from "$lib/editor/scale";
  import type { TimelineFrame, TimelineSound } from "$lib/editor/backdrop";
  import { complement, segmentAt, type Edge } from "$lib/editor/segments";
  import { formatClock, formatPrecise } from "$lib/editor/time";
  import { format, t, type Locale } from "$lib/i18n";
  import type { Sound } from "$lib/state/sound.svelte";

  import Icon from "../Icon.svelte";
  import TimelineBackdrop from "./TimelineBackdrop.svelte";
  import TimelineMinimap from "./TimelineMinimap.svelte";
  import TimelinePart from "./TimelinePart.svelte";
  import TimelineToolbar from "./TimelineToolbar.svelte";

  let {
    locale,
    editor,
    clips = null,
    frames = [],
    sound = null,
    heard = null,
    silent = false,
    leadIns = [],
    summary = true,
  }: {
    locale: Locale;
    editor: TimelineEditor;
    /// Shown and edited instead of the parts, if there are.
    clips?: ClipEditor | null;
    /// Pictures of the video, in order. They may arrive little by little.
    frames?: TimelineFrame[];
    sound?: TimelineSound | null;
    /// Whether it is heard, and how loud.
    heard?: Sound | null;
    silent?: boolean;
    /// Stretches that look removed but that a fast cut keeps.
    leadIns?: { startMs: number; realMs: number }[];
    /// How much is kept. Not needed next to a view that says more.
    summary?: boolean;
  } = $props();

  const pictured = $derived(frames.length > 0 || !!sound?.peaks.length);

  const MIN_RESTORE_PX = 34;
  /// Low enough for four rows in the usual height.
  const MIN_LANE_PX = 18;

  let root: HTMLElement;
  let stage: HTMLElement;

  let drag: TimelineDrag | null = null;

  const px = (ms: number) => timeToPx(editor.scale, ms);

  /// Kept a little beyond the borders: close up, a part would be millions of
  /// pixels wide.
  function box(startMs: number, endMs: number) {
    const clip = (value: number) => Math.min(editor.widthPx + 20, Math.max(-20, value));
    const left = clip(px(startMs));
    return { left, width: clip(px(endMs)) - left };
  }

  const ticks = $derived(rulerTicks(editor.scale));
  const gaps = $derived(
    complement(editor.segments, editor.durationMs)
      .map((gap) => ({ ...gap, ...box(gap.startMs, gap.endMs) }))
      .filter((gap) => gap.width > 0),
  );
  const markedBox = $derived(editor.marked && box(editor.marked.startMs, editor.marked.endMs));
  const playheadPx = $derived(px(editor.playheadMs));
  const playheadInView = $derived(playheadPx >= -1 && playheadPx <= editor.widthPx + 1);

  /// What the pointer and the keyboard change.
  const edited = $derived(clips ?? editor);
  const ranges = $derived(clips?.list ?? editor.segments);
  const rows = $derived(clipLanes(clips?.list ?? []));

  const draggedMs = $derived.by(() => {
    if (!edited.dragging) return null;
    const { id, edge } = edited.dragging;
    const segment = ranges.find((candidate) => candidate.id === id);
    return (edge === "start" ? segment?.startMs : segment?.endMs) ?? null;
  });

  const focusTimeline = () => root.focus({ preventScroll: true });

  // --- Pointer ------------------------------------------------------------

  const localX = (event: PointerEvent | WheelEvent) =>
    event.clientX - stage.getBoundingClientRect().left;

  function handleDown(event: PointerEvent) {
    const target = event.target as HTMLElement;
    if (event.button !== 0 || drag || target.closest(".restore")) return;

    const x = localX(event);
    const handle = target.closest<HTMLElement>("[data-edge]");
    const grab = { pointerId: event.pointerId, x, free: event.altKey };
    stage.setPointerCapture(event.pointerId);

    if (handle) {
      // Stays focused, so the arrows can finish what the pointer started.
      handle.focus({ preventScroll: true });
      const id = Number(handle.dataset.id);
      const edge = handle.dataset.edge as Edge;
      const segment = ranges.find((candidate) => candidate.id === id);
      if (!segment) return;
      const at = px(edge === "start" ? segment.startMs : segment.endMs);
      edited.beginDrag(id, edge);
      drag = new TimelineDrag(editor, { ...grab, target: { drags: edited, x: at } });
    } else if (clips && target.closest(".track")) {
      focusTimeline();
      const under = target.closest<HTMLElement>("[data-id]");
      clips.select(under ? Number(under.dataset.id) : null);
      clips.beginDraw(pxToTime(editor.scale, x));
      drag = new TimelineDrag(editor, { ...grab, target: { drags: clips, x } });
    } else {
      focusTimeline();
      if (target.closest(".track")) {
        editor.select(segmentAt(editor.segments, pxToTime(editor.scale, x))?.id ?? null);
      }
      drag = new TimelineDrag(editor, grab);
    }
  }

  function handleMove(event: PointerEvent) {
    if (event.pointerId === drag?.pointerId) drag.move(localX(event), event.altKey);
  }

  function handleUp(event: PointerEvent) {
    if (event.pointerId !== drag?.pointerId) return;
    drag.finish(event.type === "pointerup");
    drag = null;
  }

  function handleWheel(event: WheelEvent) {
    event.preventDefault();
    const unit = event.deltaMode === WheelEvent.DOM_DELTA_LINE ? 33 : 1;
    const dx = event.deltaX * unit;
    const dy = event.deltaY * unit;
    if (event.shiftKey || Math.abs(dx) > Math.abs(dy)) {
      editor.pan(dx || dy);
      return;
    }
    // A pinch on a touchpad arrives as Ctrl+wheel, in much smaller steps.
    const speed = event.ctrlKey ? 0.01 : 0.004;
    editor.zoom(Math.exp(dy * speed), pxToTime(editor.scale, localX(event)));
  }

  // --- Keyboard -----------------------------------------------------------

  function handlePlayheadKey(event: KeyboardEvent) {
    if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
    editor.stepFrames(event.key === "ArrowUp" ? 1 : -1);
    event.preventDefault();
    event.stopPropagation();
  }
</script>

<section class="timeline" bind:this={root} tabindex="-1" aria-label={t(locale, "timeline.title")}>
  <TimelineToolbar {locale} {editor} {clips} {summary} sound={heard} {silent} onDone={focusTimeline} />

  <!-- The pointer's side of controls that the keyboard reaches one by one. -->
  <div
    class="stage"
    role="presentation"
    bind:this={stage}
    bind:clientWidth={null, (width) => editor.resize(width ?? 0)}
    onmousedown={(event) => event.preventDefault()}
    onpointerdown={handleDown}
    onpointermove={handleMove}
    onpointerup={handleUp}
    onpointercancel={handleUp}
    onlostpointercapture={handleUp}
    onwheel={handleWheel}
  >
    <div class="ruler" aria-hidden="true">
      {#each ticks as tick (tick.ms)}
        <div class={["tick", { main: tick.label }]} style:left="{px(tick.ms)}px">
          {#if tick.label}<span>{tick.label}</span>{/if}
        </div>
      {/each}
    </div>

    <div
      class={["track", { pictured, drawable: clips }]}
      style:height="{Math.max(64, rows.count * MIN_LANE_PX)}px"
    >
      {#if pictured}
        <TimelineBackdrop scale={editor.scale} {frames} {sound} />
      {/if}

      {#each clips ? [] : gaps as gap (gap.startMs)}
        <div class="gap" style:left="{gap.left}px" style:width="{gap.width}px">
          {#if gap.width >= MIN_RESTORE_PX}
            {@const label = format(locale, "timeline.restoreRange", {
              start: formatClock(gap.startMs),
              end: formatClock(gap.endMs),
            })}
            <button
              type="button"
              class="restore"
              title={label}
              aria-label={label}
              onclick={() => editor.restore(gap.startMs)}
            >
              <Icon name="restore" size={16} />
            </button>
          {/if}
        </div>
      {/each}

      {#each clips ? [] : leadIns as { realMs, startMs } (startMs)}
        {@const { left, width } = box(realMs, startMs)}
        <div class="lead-in" style:left="{left}px" style:width="{width}px"></div>
      {/each}

      {#each ranges as segment, index (segment.id)}
        <TimelinePart
          {locale}
          editor={edited}
          {segment}
          number={index + 1}
          noun={clips ? "clips.clip" : "timeline.part"}
          label={clips ? `${index + 1} · ${clips.nameOf(segment)}` : segment.name}
          lane={rows.lanes.get(segment.id)}
          lanes={clips ? rows.count : undefined}
          {...box(segment.startMs, segment.endMs)}
          onReveal={(ms) => !drag && editor.reveal(ms)}
        />
      {/each}

      {#each editor.shownKeyframes as ms (ms)}
        <div class="keyframe" style:left="{px(ms)}px"></div>
      {/each}

      {#if markedBox}
        <div class="marked" style:left="{markedBox.left}px" style:width="{markedBox.width}px"></div>
      {/if}
    </div>

    {#if editor.snap}
      <div class="guide" style:left="{px(editor.snap.ms)}px"></div>
    {/if}

    {#if playheadInView}
      <div
        class="playhead"
        style:left="{playheadPx}px"
        role="slider"
        tabindex="0"
        aria-label={t(locale, "timeline.playhead")}
        aria-orientation="horizontal"
        aria-valuemin={0}
        aria-valuemax={editor.durationMs}
        aria-valuenow={editor.playheadMs}
        aria-valuetext={formatPrecise(editor.playheadMs)}
        onkeydown={handlePlayheadKey}
      ></div>
    {/if}

    {#if draggedMs !== null}
      <output
        class="bubble"
        style:left="{Math.min(editor.widthPx - 60, Math.max(60, px(draggedMs)))}px"
      >
        {formatPrecise(draggedMs)}
        {#if editor.snap?.kind === "keyframe"}({t(locale, "timeline.keyframe")}){/if}
      </output>
    {/if}
  </div>

  <TimelineMinimap {editor} {ranges} />
</section>

<style>
  .timeline {
    display: grid;
    /* Without this the parts' width would stop the timeline from shrinking. */
    grid-template-columns: minmax(0, 1fr);
    gap: 8px;
    padding: 12px 16px;
    border-top: 1px solid var(--border);
    background: var(--bg-elevated);
    user-select: none;
  }

  .timeline:focus {
    outline: none;
  }

  .timeline:focus-visible {
    box-shadow: inset 0 0 0 2px var(--focus);
  }

  .stage {
    position: relative;
    touch-action: none;
  }

  .ruler {
    position: relative;
    height: 26px;
    overflow: clip;
    cursor: ew-resize;
  }

  .tick {
    position: absolute;
    bottom: 0;
    height: 5px;
    border-left: 1px solid var(--border-strong);
  }

  .tick.main {
    height: 100%;
  }

  .tick span {
    padding-left: 5px;
    color: var(--muted);
    font-size: var(--size-xs);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .track {
    position: relative;
    border-radius: var(--radius-sm);
    background: var(--preview-bg);
    overflow: clip;
  }

  /* The parts let the pictures through, and what is removed is dimmed. */
  .track.pictured {
    --part: transparent;
    --part-selected: var(--mark-soft);
    --part-label-shadow: 0 0 3px var(--preview-bg), 0 0 6px var(--preview-bg);
  }

  .track.drawable {
    --part: var(--mark);
    --part-selected: var(--mark-strong);
    --part-label-shadow: 0 0 3px var(--preview-bg), 0 0 6px var(--preview-bg);
    cursor: crosshair;
  }

  .pictured .gap {
    background-color: var(--veil);
  }

  .gap,
  .marked {
    position: absolute;
    inset-block: 0;
  }

  .gap {
    display: grid;
    place-items: center;
    background-image: repeating-linear-gradient(
      -45deg,
      transparent 0 6px,
      var(--surface-hover) 6px 7px
    );
  }

  .lead-in {
    position: absolute;
    inset-block: 0;
    border-left: 2px dashed var(--accent);
    background: var(--mark);
    pointer-events: none;
  }

  .restore {
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    padding: 0;
    border: 1px solid var(--border-strong);
    border-radius: 50%;
    background: var(--bg-elevated);
    color: var(--muted);
  }

  .restore:hover {
    color: var(--text);
  }

  .restore:focus-visible {
    outline: 2px solid var(--accent-strong);
    outline-offset: -3px;
  }

  .keyframe {
    position: absolute;
    bottom: 0;
    width: 1px;
    height: 12px;
    background: var(--accent);
    pointer-events: none;
  }

  .marked {
    border-inline: 2px solid var(--accent-strong);
    background: var(--danger-line);
    pointer-events: none;
  }

  /* In this mode it is what will be kept, not what will go. */
  .drawable .marked {
    background: var(--mark);
  }

  .guide,
  .playhead {
    position: absolute;
    inset-block: 0;
  }

  .guide {
    width: 1px;
    background: var(--accent-strong);
    pointer-events: none;
  }

  .playhead {
    width: 2px;
    margin-left: -1px;
    background: var(--danger);
    pointer-events: none;
  }

  .playhead::before {
    content: "";
    position: absolute;
    top: 0;
    left: -5px;
    width: 12px;
    height: 12px;
    border-radius: 3px 3px 6px 6px;
    background: var(--danger);
  }

  .playhead:focus-visible {
    outline: 2px solid var(--accent-strong);
    outline-offset: 2px;
  }

  .bubble {
    position: absolute;
    bottom: calc(100% + 4px);
    padding: 4px 8px;
    border-radius: var(--radius-sm);
    background: var(--accent-strong);
    color: var(--ink);
    font-size: var(--size-xs);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
    transform: translateX(-50%);
    pointer-events: none;
  }
</style>
