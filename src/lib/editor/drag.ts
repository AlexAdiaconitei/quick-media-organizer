import type { TimelineEditor } from "./editor.svelte";
import { pxToTime } from "./scale";
import type { Edge } from "./segments";

/// Pixels a pointer has to travel before a press becomes a drag.
const THRESHOLD_PX = 2;
/// Dragging this close to a border moves the view.
const PAN_ZONE_PX = 16;

export interface Grab {
  pointerId: number;
  /// From the left of the track.
  x: number;
  /// Moves freely, without sticking to anything.
  free: boolean;
  /// The edge that was grabbed; otherwise it is the playhead.
  edge?: { id: number; edge: Edge; x: number };
}

/// One pointer dragging an edge or the playhead. Events only take note of where
/// it is: the work is done once per frame, however many arrive.
export class TimelineDrag {
  readonly pointerId: number;
  #editor: TimelineEditor;
  #edge: boolean;
  #startX: number;
  #x: number;
  /// From the edge to where it was grabbed, so it does not jump.
  #offset: number;
  #free: boolean;
  #moved = false;
  #dirty = false;
  #last = performance.now();
  #frame: number;

  constructor(editor: TimelineEditor, { pointerId, x, free, edge }: Grab) {
    this.pointerId = pointerId;
    this.#editor = editor;
    this.#edge = !!edge;
    this.#startX = x;
    this.#x = x;
    this.#offset = edge ? x - edge.x : 0;
    this.#free = free;
    if (edge) editor.beginDrag(edge.id, edge.edge);
    else editor.scrubTo(pxToTime(editor.scale, x), this.#snaps);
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
    if (!this.#edge) this.#editor.endScrub();
    else if (keep) this.#editor.endDrag();
    else this.#editor.cancelDrag();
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
    if (this.#edge) this.#editor.dragTo(ms, this.#snaps);
    else this.#editor.scrubTo(ms, this.#snaps);
  }
}
