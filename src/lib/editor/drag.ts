import type { TimelineEditor } from "./editor.svelte";
import { pxToTime } from "./scale";

/// Pixels a pointer has to travel before a press becomes a drag.
const THRESHOLD_PX = 2;
/// Dragging this close to a border moves the view.
const PAN_ZONE_PX = 16;

/// What follows the pointer, once it has begun to.
export interface Draggable {
  dragTo(ms: number, snap: boolean): void;
  endDrag(): void;
  cancelDrag(): void;
}

export interface Grab {
  pointerId: number;
  /// From the left of the track.
  x: number;
  /// Moves freely, without sticking to anything.
  free: boolean;
  /// What was grabbed, and where it is; otherwise it is the playhead.
  target?: { drags: Draggable; x: number };
}

/// One pointer dragging an edge, a new clip or the playhead. Events only take note of where
/// it is: the work is done once per frame, however many arrive.
export class TimelineDrag {
  readonly pointerId: number;
  #editor: TimelineEditor;
  #target: Draggable | null;
  #startX: number;
  #x: number;
  /// From the edge to where it was grabbed, so it does not jump.
  #offset: number;
  #free: boolean;
  #moved = false;
  #dirty = false;
  #last = performance.now();
  #frame: number;

  constructor(editor: TimelineEditor, { pointerId, x, free, target }: Grab) {
    this.pointerId = pointerId;
    this.#editor = editor;
    this.#target = target?.drags ?? null;
    this.#startX = x;
    this.#x = x;
    this.#offset = target ? x - target.x : 0;
    this.#free = free;
    if (!target) editor.scrubTo(pxToTime(editor.scale, x), this.#snaps);
    this.#frame = requestAnimationFrame(this.#follow);
  }

  move(x: number, free: boolean) {
    this.#x = x;
    this.#free = free;
    this.#dirty = true;
    if (Math.abs(x - this.#startX) >= THRESHOLD_PX) this.#moved = true;
  }

  finish(keep: boolean) {
    this.#apply();
    cancelAnimationFrame(this.#frame);
    if (!this.#target) this.#editor.endScrub();
    else if (keep) this.#target.endDrag();
    else this.#target.cancelDrag();
  }

  get #snaps() {
    return this.#editor.snapping && !this.#free;
  }

  #follow = (now: number) => {
    this.#frame = requestAnimationFrame(this.#follow);
    const elapsed = Math.min(50, now - this.#last);
    this.#last = now;
    if (!this.#moved) return;

    const { view, durationMs, widthPx } = this.#editor;
    const beyond =
      Math.min(0, this.#x - PAN_ZONE_PX) + Math.max(0, this.#x - (widthPx - PAN_ZONE_PX));
    if (beyond !== 0 && view.spanMs < durationMs) {
      this.#editor.pan(Math.max(-80, Math.min(80, beyond)) * 0.02 * elapsed);
      this.#dirty = true;
    }
    this.#apply();
  };

  #apply() {
    if (!this.#moved || !this.#dirty) return;
    this.#dirty = false;
    const { scale, widthPx } = this.#editor;
    const ms = pxToTime(scale, Math.min(widthPx, Math.max(0, this.#x - this.#offset)));
    if (this.#target) this.#target.dragTo(ms, this.#snaps);
    else this.#editor.scrubTo(ms, this.#snaps);
  }
}
