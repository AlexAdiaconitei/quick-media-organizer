import { SvelteSet } from "svelte/reactivity";

import {
  addClip,
  CLIP_NAMES,
  clipLimits,
  createClips,
  duplicateClip,
  moveClip,
  moveClipEdge,
  removeClip,
  renameClip,
  templateName,
  type Clip,
  type Clips,
} from "./clips";
import type { RangeEditor, TimelineEditor } from "./editor.svelte";
import { commit, createHistory, redo, undo, type History } from "./history";
import { MIN_SEGMENT_MS, type Edge, type Range } from "./segments";

export interface ClipOptions {
  /// Of the video, without its extension.
  video: string;
  clips?: readonly (Range & { name?: string | null })[];
  template?: string | null;
}

/// The clips being taken out of one video. They have their own list and
/// history; the playhead, the marks and the zoom are those of the timeline.
export class ClipEditor implements RangeEditor {
  readonly timeline: TimelineEditor;
  readonly video: string;

  /// For the names of the clips that have none of their own.
  template = $state(CLIP_NAMES);
  dragging = $state.raw<{ id: number; edge: Edge } | null>(null);

  #history: History<Clips> = $state.raw(createHistory<Clips>([]));
  #draft = $state.raw<Clips | null>(null);
  #selectedId = $state<number | null>(null);
  #checked = new SvelteSet<number>();
  /// Where a new clip is being drawn from.
  #drawFrom: number | null = null;

  list = $derived(this.#draft ?? this.#history.present);
  /// Without the change being dragged, which may still be dropped.
  kept = $derived(this.#history.present);
  selected: Clip | null = $derived(
    this.list.find((clip) => clip.id === this.#selectedId) ?? null,
  );
  /// Those to export when not all of them are.
  checked: Clips = $derived(this.list.filter(({ id }) => this.#checked.has(id)));
  /// There is nothing to save.
  empty = $derived(this.kept.length === 0 && this.template === CLIP_NAMES);
  canUndo = $derived(this.#history.past.length > 0);
  canRedo = $derived(this.#history.future.length > 0);
  canAdd: boolean = $derived.by(() => {
    const { marked } = this.timeline;
    return !!marked && marked.endMs - marked.startMs >= MIN_SEGMENT_MS;
  });
  /// The one being played, if any.
  playing: Clip | null = $derived.by(() => {
    const range = this.timeline.playingRange;
    return this.list.find((clip) => clip === range) ?? null;
  });

  constructor(timeline: TimelineEditor, { video, clips = [], template }: ClipOptions) {
    this.timeline = timeline;
    this.video = video;
    if (template) this.template = template;
    this.#history = createHistory(createClips(clips, timeline.durationMs));
  }

  get fps() {
    return this.timeline.fps;
  }

  nameOf(clip: Clip): string {
    return clip.name ?? this.autoName(clip);
  }

  autoName(clip: Clip): string {
    return templateName(this.template, this.video, this.list.indexOf(clip) + 1);
  }

  /// Empty, it goes back to the usual one.
  setTemplate(template: string) {
    this.template = template.trim() || CLIP_NAMES;
  }

  // --- List ---------------------------------------------------------------

  select(id: number | null) {
    this.#selectedId = id;
  }

  /// Selects it and shows where it starts.
  goTo(id: number) {
    this.select(id);
    this.timeline.seek(this.#edgeTime(id, "start"));
  }

  isChecked(id: number): boolean {
    return this.#checked.has(id);
  }

  check(id: number, checked: boolean) {
    if (checked) this.#checked.add(id);
    else this.#checked.delete(id);
  }

  checkAll(checked: boolean) {
    for (const { id } of this.list) this.check(id, checked);
  }

  /// What is marked becomes a clip.
  add() {
    const { marked } = this.timeline;
    if (!marked || !this.canAdd) return;
    this.#append(addClip(this.kept, marked));
    this.timeline.clearMarks();
  }

  duplicate(id = this.#selectedId) {
    if (id === null) return;
    const before = this.kept;
    this.#apply(duplicateClip(before, id));
    this.#select(this.kept.find((clip) => !before.some((other) => other.id === clip.id)));
  }

  remove(id = this.#selectedId) {
    if (id === null) return;
    const index = this.kept.findIndex((clip) => clip.id === id);
    this.#apply(removeClip(this.kept, id));
    this.#checked.delete(id);
    // So that several can be removed in a row.
    if (this.#selectedId === id) this.select((this.kept[index] ?? this.kept.at(-1))?.id ?? null);
  }

  /// Moves in a row count as one, until `finishMove`.
  move(id: number, toIndex: number) {
    this.#apply(moveClip(this.kept, id, toIndex), `move ${id}`);
  }

  finishMove = () => this.finishNudge();

  rename(id: number, name: string) {
    const clip = this.kept.find((candidate) => candidate.id === id);
    // Accepting the suggested name is not choosing one.
    const own = clip && !clip.name && name.trim() === this.autoName(clip) ? "" : name;
    this.#apply(renameClip(this.kept, id, own));
  }

  startOver() {
    this.timeline.clearMarks();
    this.#apply(this.kept.length > 0 ? [] : this.kept);
  }

  undo() {
    if (!this.dragging) this.#history = undo(this.#history);
  }

  redo() {
    if (!this.dragging) this.#history = redo(this.#history);
  }

  // --- Playing ------------------------------------------------------------

  play(id = this.#selectedId) {
    const clip = this.list.find((candidate) => candidate.id === id);
    if (!clip) return;
    this.select(clip.id);
    this.timeline.playRanges([clip]);
  }

  /// One after another, as they are listed.
  playAll() {
    this.timeline.playRanges(this.list);
  }

  // --- Edges --------------------------------------------------------------

  limits(id: number, edge: Edge): Range | null {
    const clip = this.list.find((candidate) => candidate.id === id);
    return clip ? clipLimits(clip, edge, this.timeline.durationMs) : null;
  }

  beginDrag(id: number, edge: Edge) {
    this.timeline.pause();
    this.select(id);
    this.dragging = { id, edge };
  }

  /// A new clip, from here to wherever the pointer goes.
  beginDraw(ms: number) {
    const { timeline } = this;
    timeline.scrubTo(ms);
    this.#drawFrom = timeline.snap?.ms ?? timeline.toFrame(ms);
    timeline.endScrub();
  }

  dragTo(ms: number, snap = this.timeline.snapping) {
    const { timeline } = this;
    const edges = this.kept.flatMap((clip) => [clip.startMs, clip.endMs]);
    const found = snap ? timeline.snapTo(ms, timeline.playheadMs, edges) : null;
    const at = found?.ms ?? timeline.toFrame(ms);
    if (this.#drawFrom !== null) {
      const drawn = addClip(this.kept, {
        startMs: Math.min(at, this.#drawFrom),
        endMs: Math.max(at, this.#drawFrom),
      });
      const isNew = drawn !== this.kept;
      this.#draft = isNew ? drawn : null;
      const edge = at < this.#drawFrom ? "start" : "end";
      this.dragging = isNew ? { id: drawn[drawn.length - 1].id, edge } : null;
    } else if (this.dragging) {
      const { id, edge } = this.dragging;
      this.#draft = moveClipEdge(this.kept, id, edge, at, timeline.durationMs);
    } else {
      return;
    }
    if (!this.dragging) return;
    const real = this.#edgeTime(this.dragging.id, this.dragging.edge);
    timeline.snap = found?.ms === real ? found : null;
    timeline.showFrame(real);
  }

  endDrag() {
    const moved = this.#draft;
    const { dragging } = this;
    const drew = this.#drawFrom !== null;
    this.#stopDragging();
    if (!moved || !dragging || moved === this.kept) {
      this.timeline.showFrame(this.timeline.playheadMs);
      return;
    }
    if (drew) this.#append(moved);
    else this.#apply(moved);
    this.timeline.seek(this.#edgeTime(dragging.id, dragging.edge));
  }

  cancelDrag() {
    this.#stopDragging();
    this.timeline.showFrame(this.timeline.playheadMs);
  }

  /// Presses in a row are undone together, until `finishNudge`.
  nudgeEdge(id: number, edge: Edge, frames: number) {
    const ms = this.timeline.step(this.#edgeTime(id, edge), frames);
    this.#placeEdge(id, edge, ms, `${edge} ${id}`);
  }

  finishNudge() {
    if (this.#history.tag !== undefined) this.#history = { ...this.#history, tag: undefined };
  }

  setEdge(id: number, edge: Edge, ms: number) {
    this.#placeEdge(id, edge, this.timeline.toFrame(ms));
  }

  /// Moves the end of a clip.
  setLength(id: number, ms: number) {
    this.setEdge(id, "end", this.#edgeTime(id, "start") + ms);
  }

  // --- Internals ----------------------------------------------------------

  #apply(next: Clips, tag?: string) {
    this.#history = commit(this.#history, next, tag);
  }

  #append(next: Clips) {
    if (next === this.kept) return;
    this.#apply(next);
    this.#select(next.at(-1));
  }

  #select(clip: Clip | undefined) {
    if (!clip) return;
    // The number may have been of one that was undone.
    this.#checked.delete(clip.id);
    this.select(clip.id);
  }

  #placeEdge(id: number, edge: Edge, ms: number, tag?: string) {
    const next = moveClipEdge(this.kept, id, edge, ms, this.timeline.durationMs);
    if (next === this.kept) return;
    this.#apply(next, tag);
    this.timeline.seek(this.#edgeTime(id, edge));
  }

  #edgeTime(id: number, edge: Edge): number {
    const clip = this.list.find((candidate) => candidate.id === id);
    return (edge === "start" ? clip?.startMs : clip?.endMs) ?? 0;
  }

  #stopDragging() {
    this.dragging = null;
    this.#drawFrom = null;
    this.#draft = null;
    this.timeline.snap = null;
  }
}
