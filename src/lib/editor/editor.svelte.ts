import { commit, createHistory, redo, undo, type History } from "./history";
import { centerOn, fitView, panBy, pxToTime, reveal, zoomAt, type Scale, type View } from "./scale";
import {
  createSegments,
  edgeLimits,
  joinWithNext,
  moveEdge,
  removeRange,
  removeSegment,
  restoreAt,
  segmentAt,
  splitAt,
  stretchFrom,
  type Edge,
  type Range,
  type Segment,
  type Segments,
} from "./segments";
import { snapTime, type Snap } from "./snap";
import { frameAt, frameTime, lastFrameTime, toFrame } from "./time";

/// What the timeline needs from whatever shows the video. While playing, the
/// player reports back through `playedTo` and `stopped`.
export interface FramePlayer {
  show(ms: number): void;
  /// Negative rates play backwards.
  play(rate: number): void;
  pause(): void;
}

/// Whatever has ranges whose edges can be moved on the timeline.
export interface RangeEditor {
  readonly fps: number;
  readonly selected: Segment | null;
  select(id: number | null): void;
  /// How far an edge can go.
  limits(id: number, edge: Edge): Range | null;
  nudgeEdge(id: number, edge: Edge, frames: number): void;
  finishNudge(): void;
  setEdge(id: number, edge: Edge, ms: number): void;
}

export interface TimelineOptions {
  durationMs: number;
  fps: number;
  /// What is kept. The whole video by default.
  segments?: readonly (Range & { name?: string })[];
  keyframes?: readonly number[];
}

const SNAP_PX = 7;
/// Closer than this, keyframes are a texture rather than something to aim at.
const MIN_KEYFRAME_PX = 28;
const MAX_RATE = 8;
/// The player reports about 60 times a second. A cut closer than this may be
/// over by the next time.
const LOOK_AHEAD_MS = 25;

/// The state of one video being edited: what is kept, where the playhead is and
/// which stretch is on screen. Knows nothing about the DOM nor the backend.
export class TimelineEditor implements RangeEditor {
  readonly durationMs: number;
  readonly fps: number;

  keyframes = $state.raw<readonly number[]>([]);
  playheadMs = $state(0);
  /// Zero while paused, negative backwards.
  rate = $state(0);
  snapping = $state(true);
  /// Playing only what is kept, as the exported video would, or the ranges of
  /// `playRanges`.
  showingResult = $state(false);
  /// The one of `playRanges` that is being played.
  playingRange = $state.raw<Range | null>(null);
  /// What the edge or playhead being dragged is stuck to.
  snap = $state.raw<Snap | null>(null);
  dragging = $state.raw<{ id: number; edge: Edge } | null>(null);
  widthPx = $state(0);

  #history: History<Segments> = $state.raw(createHistory<Segments>([]));
  #draft = $state.raw<Segments | null>(null);
  #view = $state.raw<View>({ startMs: 0, spanMs: 1 });
  #selectedId = $state<number | null>(null);
  #markIn = $state<number | null>(null);
  #markOut = $state<number | null>(null);
  #player: FramePlayer | null = null;
  /// Those of `playRanges` after the one being played.
  #next: readonly Range[] = [];

  segments = $derived(this.#draft ?? this.#history.present);
  /// Without the change being dragged, which may still be dropped.
  kept = $derived(this.#history.present);
  /// The whole video stays, in one part.
  untouched = $derived.by(
    () =>
      this.kept.length === 1 &&
      this.kept[0].startMs === 0 &&
      this.kept[0].endMs === this.durationMs,
  );
  selected: Segment | null = $derived(
    this.segments.find((segment) => segment.id === this.#selectedId) ?? null,
  );
  /// The marked stretch. With a single mark, it reaches the playhead from it,
  /// or from the start of the video.
  marked: Range | null = $derived.by(() => {
    if (this.#markIn === null && this.#markOut === null) return null;
    const startMs = this.#markIn ?? 0;
    const endMs = this.#markOut ?? this.playheadMs;
    return endMs > startMs ? { startMs, endMs } : null;
  });
  hasMarks = $derived(this.#markIn !== null || this.#markOut !== null);

  scale: Scale = $derived.by(() => {
    const scale = {
      view: this.#view,
      widthPx: this.widthPx,
      durationMs: this.durationMs,
      fps: this.fps,
    };
    // A narrower window may leave the closest zoom out of range.
    return { ...scale, view: zoomAt(scale, 1, scale.view.startMs) };
  });
  view = $derived(this.scale.view);

  /// The keyframes in view, or none while they are too close together.
  shownKeyframes: readonly number[] = $derived.by(() => {
    const { startMs, spanMs } = this.view;
    const inView = this.keyframes.filter((ms) => ms >= startMs && ms <= startMs + spanMs);
    return inView.length * MIN_KEYFRAME_PX <= this.widthPx ? inView : [];
  });

  canUndo = $derived(this.#history.past.length > 0);
  canRedo = $derived(this.#history.future.length > 0);
  canSplit = $derived(splitAt(this.segments, this.playheadMs) !== this.segments);
  canRemove = $derived(this.marked !== null || this.selected !== null);
  canJoin = $derived(this.selected !== null && this.selected !== this.segments.at(-1));
  canRestore = $derived(!segmentAt(this.segments, this.playheadMs));

  constructor({ durationMs, fps, segments, keyframes = [] }: TimelineOptions) {
    this.durationMs = durationMs;
    this.fps = fps;
    this.keyframes = keyframes;
    this.#history = createHistory(
      createSegments(segments ?? [{ startMs: 0, endMs: durationMs }], durationMs),
    );
    this.#view = fitView(durationMs);
  }

  // --- Player -------------------------------------------------------------

  /// Returns the function that disconnects it.
  connect(player: FramePlayer): () => void {
    this.#player = player;
    player.show(this.playheadMs);
    return () => {
      if (this.#player !== player) return;
      this.#player = null;
      this.stopped();
    };
  }

  play(rate: number) {
    if (rate > 0 && this.playheadMs >= lastFrameTime(this.durationMs, this.fps)) this.seek(0);
    this.rate = rate;
    if (rate < 0) {
      this.showingResult = false;
      this.playingRange = null;
    }
    this.#player?.play(rate);
  }

  /// From the playhead, or from the beginning if nothing is kept after it.
  playResult() {
    const [first] = this.segments;
    if (!first) return;
    const next = stretchFrom(this.segments, this.playheadMs + LOOK_AHEAD_MS);
    if (!next || this.playheadMs < next.startMs) this.seek((next ?? first).startMs);
    this.showingResult = true;
    this.play(1);
  }

  /// These and nothing else, one after another, wherever they are.
  playRanges(ranges: readonly Range[]) {
    const [first, ...next] = ranges;
    if (!first) return;
    this.seek(first.startMs);
    this.playingRange = first;
    this.#next = next;
    this.showingResult = true;
    this.play(1);
  }

  pause() {
    this.showingResult = false;
    this.playingRange = null;
    if (this.rate === 0) return;
    this.rate = 0;
    this.#player?.pause();
    this.#player?.show(this.playheadMs);
  }

  togglePlay() {
    if (this.rate === 0) this.play(1);
    else this.pause();
  }

  /// `J` and `L`: each press in the same direction doubles the speed.
  shuttle(direction: 1 | -1) {
    const sameWay = this.rate * direction > 0;
    this.play(sameWay ? direction * Math.min(MAX_RATE, Math.abs(this.rate) * 2) : direction);
  }

  /// Called by the player as it advances.
  playedTo(ms: number) {
    if (this.rate === 0) return;
    if (this.playingRange ? this.#goToNextRange(ms) : this.showingResult && this.#skipRemoved(ms)) {
      return;
    }
    const last = lastFrameTime(this.durationMs, this.fps);
    this.playheadMs = Math.min(last, frameTime(frameAt(ms, this.fps), this.fps));
    this.#view = reveal(this.scale, this.playheadMs);
    if (this.rate > 0 ? this.playheadMs >= last : ms <= 0) this.pause();
  }

  /// Called by the player when it stops on its own.
  stopped() {
    this.rate = 0;
    this.showingResult = false;
    this.playingRange = null;
  }

  #goToNextRange(ms: number): boolean {
    const end = this.playingRange?.endMs ?? 0;
    // The last frame of the video may be the last one to be reported.
    const last = Math.min(end, lastFrameTime(this.durationMs, this.fps));
    if (ms + LOOK_AHEAD_MS * this.rate < last) return false;
    const [next, ...rest] = this.#next;
    if (!next) {
      this.pause();
      return true;
    }
    this.playingRange = next;
    this.#next = rest;
    this.playheadMs = this.#visibleFrame(toFrame(next.startMs, this.fps));
    this.#view = reveal(this.scale, this.playheadMs);
    this.#player?.show(this.playheadMs);
    // It stops on its own at the end of the video.
    this.#player?.play(this.rate);
    return true;
  }

  /// Goes on at the next part when what is kept is about to end.
  #skipRemoved(ms: number): boolean {
    const ahead = ms + LOOK_AHEAD_MS * this.rate;
    const stretch = stretchFrom(this.segments, ms);
    if (stretch && ms >= stretch.startMs && ahead < stretch.endMs) return false;
    const next = stretch && ms < stretch.startMs ? stretch : stretchFrom(this.segments, ahead);
    if (!next) {
      this.pause();
      return true;
    }
    // Already on its way there.
    if (next.startMs > ms) {
      this.playheadMs = toFrame(next.startMs, this.fps);
      this.#view = reveal(this.scale, this.playheadMs);
      this.#player?.show(this.playheadMs);
    }
    return true;
  }

  // --- Playhead -----------------------------------------------------------

  seek(ms: number) {
    this.pause();
    this.playheadMs = Math.min(
      lastFrameTime(this.durationMs, this.fps),
      toFrame(Math.max(0, ms), this.fps),
    );
    this.#view = reveal(this.scale, this.playheadMs);
    this.#player?.show(this.playheadMs);
  }

  /// Follows the pointer, so it may stick to an edge or a keyframe.
  scrubTo(ms: number, snap = this.snapping) {
    const edges = this.segments.flatMap((segment) => [segment.startMs, segment.endMs]);
    this.snap = snap ? this.snapTo(ms, null, edges) : null;
    this.seek(this.snap?.ms ?? ms);
  }

  endScrub() {
    this.snap = null;
  }

  stepFrames(count: number) {
    this.seek(this.step(this.playheadMs, count));
  }

  stepSeconds(count: number) {
    this.seek(this.playheadMs + count * 1000);
  }

  /// Unlike the steps, it goes on playing from there.
  jump(seconds: number) {
    const { rate, showingResult } = this;
    this.stepSeconds(seconds);
    if (rate === 0 || this.playheadMs >= lastFrameTime(this.durationMs, this.fps)) return;
    this.play(rate);
    this.showingResult = showingResult;
  }

  // --- Editing ------------------------------------------------------------

  select(id: number | null) {
    this.#selectedId = id;
  }

  markIn() {
    if (this.#markOut !== null && this.#markOut <= this.playheadMs) this.#markOut = null;
    this.#markIn = this.playheadMs;
  }

  markOut() {
    if (this.#markIn !== null && this.#markIn >= this.playheadMs) this.#markIn = null;
    this.#markOut = this.playheadMs;
  }

  clearMarks() {
    this.#markIn = null;
    this.#markOut = null;
  }

  split() {
    this.#apply(splitAt(this.segments, this.playheadMs));
  }

  /// Removes what is marked or, without marks, the selected part.
  remove() {
    if (this.marked) {
      this.#apply(removeRange(this.segments, this.marked.startMs, this.marked.endMs));
      this.clearMarks();
    } else if (this.selected) {
      this.#apply(removeSegment(this.segments, this.selected.id));
      this.#selectedId = null;
    }
  }

  restore(ms = this.playheadMs) {
    this.#apply(restoreAt(this.segments, ms, this.durationMs));
  }

  removePart(id: number) {
    this.#apply(removeSegment(this.segments, id));
    if (this.#selectedId === id) this.#selectedId = null;
  }

  /// Removes everything else.
  keepOnly({ startMs, endMs }: Range) {
    const head = removeRange(this.segments, 0, startMs);
    this.#apply(removeRange(head, endMs, this.durationMs));
  }

  startOver() {
    this.clearMarks();
    this.#apply(createSegments([{ startMs: 0, endMs: this.durationMs }], this.durationMs));
  }

  join() {
    if (this.selected) this.#apply(joinWithNext(this.segments, this.selected.id));
  }

  undo() {
    if (!this.dragging) this.#history = undo(this.#history);
  }

  redo() {
    if (!this.dragging) this.#history = redo(this.#history);
  }

  // --- Edges --------------------------------------------------------------

  limits(id: number, edge: Edge): Range | null {
    return edgeLimits(this.segments, id, edge, this.durationMs);
  }

  beginDrag(id: number, edge: Edge) {
    this.pause();
    this.select(id);
    this.dragging = { id, edge };
  }

  dragTo(ms: number, snap = this.snapping) {
    if (!this.dragging) return;
    const { id, edge } = this.dragging;
    // Always from the list as it was, so a drag leaves no trace of its path.
    const before = this.#history.present;
    const index = before.findIndex((segment) => segment.id === id);
    const neighbour = edge === "start" ? before[index - 1]?.endMs : before[index + 1]?.startMs;
    const limit = neighbour ?? (edge === "start" ? 0 : this.durationMs);

    const found = snap ? this.snapTo(ms, this.playheadMs, [limit]) : null;
    this.#draft = moveEdge(before, id, edge, found?.ms ?? this.toFrame(ms), this.durationMs);
    const at = this.#edgeTime(id, edge);
    this.snap = found?.ms === at ? found : null;
    this.showFrame(at);
  }

  endDrag() {
    if (!this.dragging) return;
    const { id, edge } = this.dragging;
    const moved = this.#draft;
    this.#stopDragging();
    if (!moved || moved === this.#history.present) {
      this.#player?.show(this.playheadMs);
      return;
    }
    this.#apply(moved);
    this.seek(this.#edgeTime(id, edge));
  }

  cancelDrag() {
    if (!this.dragging) return;
    this.#stopDragging();
    this.#player?.show(this.playheadMs);
  }

  /// Moves an edge by frames. Presses in a row are undone together, until
  /// `finishNudge`.
  nudgeEdge(id: number, edge: Edge, frames: number) {
    this.#placeEdge(id, edge, this.step(this.#edgeTime(id, edge), frames), `${edge} ${id}`);
  }

  finishNudge() {
    if (this.#history.tag !== undefined) this.#history = { ...this.#history, tag: undefined };
  }

  setEdge(id: number, edge: Edge, ms: number) {
    this.#placeEdge(id, edge, this.toFrame(ms));
  }

  /// Moves the end of a part.
  setLength(id: number, ms: number) {
    this.setEdge(id, "end", this.#edgeTime(id, "start") + ms);
  }

  // --- Frames -------------------------------------------------------------

  /// What a time being dragged sticks to, if anything is close enough.
  snapTo(ms: number, playheadMs: number | null, edges: readonly number[]): Snap | null {
    const reach = (SNAP_PX * this.view.spanMs) / Math.max(1, this.widthPx);
    return snapTime(ms, { playheadMs, edges, keyframes: this.shownKeyframes }, reach);
  }

  /// An edge may sit at the very end, past the start of the last frame.
  toFrame(ms: number): number {
    return Math.min(this.durationMs, toFrame(Math.max(0, ms), this.fps));
  }

  /// From a time between two frames, such as a keyframe or the end of the
  /// video, the first step back lands on the frame it belongs to.
  step(ms: number, frames: number): number {
    const frame = frameAt(ms, this.fps);
    const between = ms > frameTime(frame, this.fps);
    return frameTime(Math.max(0, frame + frames + (between && frames < 0 ? 1 : 0)), this.fps);
  }

  /// Without moving the playhead.
  showFrame(ms: number) {
    this.#player?.show(this.#visibleFrame(ms));
  }

  // --- View ---------------------------------------------------------------

  resize(widthPx: number) {
    this.widthPx = widthPx;
  }

  showView(view: View) {
    this.#view = zoomAt({ ...this.scale, view }, 1, view.startMs);
  }

  /// Below 1 it zooms in. Around the playhead, unless told otherwise or it is
  /// out of sight.
  zoom(factor: number, anchorMs?: number) {
    const { startMs, spanMs } = this.view;
    const inView = this.playheadMs >= startMs && this.playheadMs <= startMs + spanMs;
    const anchor = anchorMs ?? (inView ? this.playheadMs : startMs + spanMs / 2);
    this.#view = zoomAt(this.scale, factor, anchor);
  }

  fit() {
    this.#view = fitView(this.durationMs);
  }

  pan(deltaPx: number) {
    this.#view = panBy(this.scale, pxToTime(this.scale, deltaPx) - this.view.startMs);
  }

  centerOn(ms: number) {
    this.#view = centerOn(this.scale, ms);
  }

  reveal(ms: number) {
    this.#view = reveal(this.scale, ms);
  }

  // --- Internals ----------------------------------------------------------

  #apply(next: Segments, tag?: string) {
    this.#history = commit(this.#history, next, tag);
  }

  #placeEdge(id: number, edge: Edge, ms: number, tag?: string) {
    const next = moveEdge(this.segments, id, edge, ms, this.durationMs);
    if (next === this.segments) return;
    this.#apply(next, tag);
    this.seek(this.#edgeTime(id, edge));
  }

  #stopDragging() {
    this.dragging = null;
    this.#draft = null;
    this.snap = null;
  }

  #edgeTime(id: number, edge: Edge): number {
    const segment = this.segments.find((candidate) => candidate.id === id);
    return (edge === "start" ? segment?.startMs : segment?.endMs) ?? 0;
  }

  #visibleFrame(ms: number): number {
    return Math.min(ms, lastFrameTime(this.durationMs, this.fps));
  }
}
