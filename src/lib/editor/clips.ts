import { duration, fastDuration } from "./fastCut";
import { MIN_SEGMENT_MS, type Edge, type Range, type Segment } from "./segments";

/// Pieces to take out of a video, in the order of the user. Unlike the parts
/// that are kept, they can overlap and be anywhere.
///
/// Every operation returns a new list, or the very same one when there was
/// nothing to do, so callers can tell by comparing references.

/// Without a name, it gets one from the template.
export type Clip = Segment;
export type Clips = readonly Clip[];

export const CLIP_NAMES = "{video}_{n}";

const nextId = (clips: Clips) => clips.reduce((max, { id }) => Math.max(max, id), 0) + 1;

/// Builds a valid list from ranges of any origin.
export function createClips(
  ranges: readonly (Range & { name?: string | null })[],
  durationMs: number,
): Clips {
  return ranges
    .map(({ startMs, endMs, name }) => ({
      startMs: Math.max(0, Math.round(startMs)),
      endMs: Math.min(durationMs, Math.round(endMs)),
      ...(name ? { name } : {}),
    }))
    .filter(({ startMs, endMs }) => endMs - startMs >= MIN_SEGMENT_MS)
    .map((clip, index) => ({ id: index + 1, ...clip }));
}

/// At the end of the list.
export function addClip(clips: Clips, { startMs, endMs }: Range): Clips {
  if (endMs - startMs < MIN_SEGMENT_MS) return clips;
  return [...clips, { id: nextId(clips), startMs, endMs }];
}

/// The copy goes next to it, and gets a name of its own.
export function duplicateClip(clips: Clips, id: number): Clips {
  const index = clips.findIndex((clip) => clip.id === id);
  if (index < 0) return clips;
  const { startMs, endMs } = clips[index];
  return clips.toSpliced(index + 1, 0, { id: nextId(clips), startMs, endMs });
}

export function removeClip(clips: Clips, id: number): Clips {
  return clips.some((clip) => clip.id === id) ? clips.filter((clip) => clip.id !== id) : clips;
}

export function moveClip(clips: Clips, id: number, toIndex: number): Clips {
  const from = clips.findIndex((clip) => clip.id === id);
  const to = Math.min(clips.length - 1, Math.max(0, toIndex));
  if (from < 0 || from === to) return clips;
  return clips.toSpliced(from, 1).toSpliced(to, 0, clips[from]);
}

/// An empty name goes back to the one of the template.
export function renameClip(clips: Clips, id: number, name: string): Clips {
  const index = clips.findIndex((clip) => clip.id === id);
  const wanted = name.trim() || undefined;
  if (index < 0 || clips[index].name === wanted) return clips;
  const { name: _, ...clip } = clips[index];
  return clips.with(index, wanted ? { ...clip, name: wanted } : clip);
}

/// How far an edge can go. Other clips do not matter.
export function clipLimits(clip: Range, edge: Edge, durationMs: number): Range {
  return edge === "start"
    ? { startMs: 0, endMs: clip.endMs - MIN_SEGMENT_MS }
    : { startMs: clip.startMs + MIN_SEGMENT_MS, endMs: durationMs };
}

export function moveClipEdge(
  clips: Clips,
  id: number,
  edge: Edge,
  toMs: number,
  durationMs: number,
): Clips {
  const index = clips.findIndex((clip) => clip.id === id);
  if (index < 0) return clips;
  const limits = clipLimits(clips[index], edge, durationMs);
  const key = edge === "start" ? "startMs" : "endMs";
  const ms = Math.min(limits.endMs, Math.max(limits.startMs, toMs));
  if (clips[index][key] === ms) return clips;
  return clips.with(index, { ...clips[index], [key]: ms });
}

/// The name of the clip at a position, from 1. Without its number, all the
/// clips would have the same one.
export function templateName(template: string, video: string, number: number): string {
  const pattern = template.trim() || CLIP_NAMES;
  const numbered = pattern.includes("{n}") ? pattern : `${pattern}_{n}`;
  return numbered
    .replaceAll("{n}", String(number).padStart(2, "0"))
    .replaceAll("{video}", () => video);
}

/// The row of each clip, so that those that overlap can be told apart.
export function clipLanes(clips: Clips): { lanes: ReadonlyMap<number, number>; count: number } {
  const lanes = new Map<number, number>();
  const ends: number[] = [];
  for (const { id, startMs, endMs } of clips.toSorted((a, b) => a.startMs - b.startMs)) {
    const free = ends.findIndex((end) => end <= startMs);
    const lane = free < 0 ? ends.length : free;
    ends[lane] = endMs;
    lanes.set(id, lane);
  }
  return { lanes, count: Math.max(1, ends.length) };
}

/// How long the files with these clips last in all. It mirrors `plan_files` in
/// `src-tauri/src/cut/mod.rs`: joined, a clip that goes on where the one before
/// ended does not go back to a keyframe. `keyframes` is null for an exact cut.
export function clipsDuration(
  clips: readonly Range[],
  joined: boolean,
  keyframes: ReadonlyMap<number, number> | null,
): number {
  if (!keyframes) return duration(clips);
  const pieces: Range[] = [];
  for (const { startMs, endMs } of clips) {
    const last = pieces.at(-1);
    if (joined && last?.endMs === startMs) last.endMs = endMs;
    else pieces.push({ startMs, endMs });
  }
  return pieces.reduce((sum, piece) => sum + fastDuration([piece], keyframes), 0);
}
