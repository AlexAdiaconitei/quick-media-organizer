/// The parts of a video that are kept. A list is always in order and without
/// overlaps; two parts may touch, which is what a split leaves behind.
///
/// Every operation returns a new list, or the very same one when there was
/// nothing to do, so callers can tell by comparing references.

export interface Range {
  startMs: number;
  endMs: number;
}

export interface Segment extends Range {
  id: number;
  name?: string;
}

export type Segments = readonly Segment[];
export type Edge = "start" | "end";

/// Shorter parts are slips of the pointer rather than something to keep.
export const MIN_SEGMENT_MS = 100;

const longEnough = (range: Range) => range.endMs - range.startMs >= MIN_SEGMENT_MS;
const nextId = (segments: Segments) => segments.reduce((max, s) => Math.max(max, s.id), 0) + 1;

/// Builds a valid list from ranges of any origin.
export function createSegments(
  ranges: readonly (Range & { name?: string })[],
  durationMs: number,
): Segments {
  const sorted = ranges
    .map(({ startMs, endMs, name }) => ({
      startMs: Math.max(0, Math.round(startMs)),
      endMs: Math.min(durationMs, Math.round(endMs)),
      ...(name ? { name } : {}),
    }))
    .filter(longEnough)
    .sort((a, b) => a.startMs - b.startMs);

  const segments: Segment[] = [];
  for (const range of sorted) {
    const last = segments.at(-1);
    if (last && range.startMs < last.endMs) last.endMs = Math.max(last.endMs, range.endMs);
    else segments.push({ id: segments.length + 1, ...range });
  }
  return segments;
}

export function segmentAt(segments: Segments, ms: number): Segment | undefined {
  return segments.find((s) => ms >= s.startMs && ms < s.endMs);
}

/// What plays without a jump from a time on: the parts that touch, starting
/// with the one there or the next one.
export function stretchFrom(segments: Segments, ms: number): Range | undefined {
  const index = segments.findIndex((s) => s.endMs > ms);
  if (index < 0) return undefined;
  const { startMs } = segments[index];
  let last = index;
  while (segments[last + 1]?.startMs === segments[last].endMs) last += 1;
  return { startMs, endMs: segments[last].endMs };
}

export function splitAt(segments: Segments, ms: number): Segments {
  const index = segments.findIndex((s) => ms > s.startMs && ms < s.endMs);
  if (index < 0) return segments;
  const whole = segments[index];
  const left = { ...whole, endMs: ms };
  const right = { id: nextId(segments), startMs: ms, endMs: whole.endMs };
  return longEnough(left) && longEnough(right) ? segments.toSpliced(index, 1, left, right) : segments;
}

export function removeSegment(segments: Segments, id: number): Segments {
  return segments.some((s) => s.id === id) ? segments.filter((s) => s.id !== id) : segments;
}

/// Removes a stretch of time, whatever parts it crosses.
export function removeRange(segments: Segments, startMs: number, endMs: number): Segments {
  if (endMs <= startMs || !segments.some((s) => s.startMs < endMs && s.endMs > startMs)) {
    return segments;
  }
  let id = nextId(segments);
  return segments.flatMap((segment) => {
    if (segment.startMs >= endMs || segment.endMs <= startMs) return [segment];
    const left = { ...segment, endMs: startMs };
    const right = { ...segment, startMs: endMs };
    if (!longEnough(left)) return longEnough(right) ? [right] : [];
    if (!longEnough(right)) return [left];
    return [left, { id: id++, startMs: right.startMs, endMs: right.endMs }];
  });
}

/// Joins a part with the following one. What was removed between them returns.
export function joinWithNext(segments: Segments, id: number): Segments {
  const index = segments.findIndex((s) => s.id === id);
  if (index < 0 || index === segments.length - 1) return segments;
  const joined = { ...segments[index], endMs: segments[index + 1].endMs };
  return segments.toSpliced(index, 2, joined);
}

/// Brings back the removed stretch at a time, as part of its neighbours.
export function restoreAt(segments: Segments, ms: number, durationMs: number): Segments {
  if (ms < 0 || ms > durationMs || segmentAt(segments, ms)) return segments;
  const after = segments.findIndex((s) => s.startMs > ms);
  const nextIndex = after < 0 ? segments.length : after;
  const previous = segments[nextIndex - 1];
  const next = segments[nextIndex];
  if (previous && next) return joinWithNext(segments, previous.id);
  if (previous) {
    return previous.endMs === durationMs
      ? segments
      : segments.with(nextIndex - 1, { ...previous, endMs: durationMs });
  }
  if (next) return segments.with(0, { ...next, startMs: 0 });
  return createSegments([{ startMs: 0, endMs: durationMs }], durationMs);
}

/// How far an edge can go: up to its neighbour, the ends of the video or the
/// minimum length of its own part.
export function edgeLimits(segments: Segments, id: number, edge: Edge, durationMs: number): Range | null {
  const index = segments.findIndex((s) => s.id === id);
  if (index < 0) return null;
  const { startMs, endMs } = segments[index];
  return edge === "start"
    ? { startMs: segments[index - 1]?.endMs ?? 0, endMs: endMs - MIN_SEGMENT_MS }
    : { startMs: startMs + MIN_SEGMENT_MS, endMs: segments[index + 1]?.startMs ?? durationMs };
}

export function moveEdge(
  segments: Segments,
  id: number,
  edge: Edge,
  toMs: number,
  durationMs: number,
): Segments {
  const limits = edgeLimits(segments, id, edge, durationMs);
  if (!limits) return segments;
  const index = segments.findIndex((s) => s.id === id);
  const key = edge === "start" ? "startMs" : "endMs";
  const ms = Math.min(limits.endMs, Math.max(limits.startMs, toMs));
  if (segments[index][key] === ms) return segments;
  return segments.with(index, { ...segments[index], [key]: ms });
}

/// Everything the list does not keep.
export function complement(segments: Segments, durationMs: number): Range[] {
  const gaps: Range[] = [];
  let from = 0;
  for (const segment of segments) {
    if (segment.startMs > from) gaps.push({ startMs: from, endMs: segment.startMs });
    from = segment.endMs;
  }
  if (from < durationMs) gaps.push({ startMs: from, endMs: durationMs });
  return gaps;
}
