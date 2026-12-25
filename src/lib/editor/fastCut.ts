import type { Range } from "./segments";

/// What a cut without re-encoding really keeps. It mirrors `plan_files` in
/// `src-tauri/src/cut/mod.rs`, so that the editor can show it beforehand.

/// Closer than this, a part starts where it was asked for all that anyone can
/// tell.
const NOTICEABLE_MS = 50;

export interface FastStart {
  /// Of the part, as it was asked for.
  startMs: number;
  /// Where it will really start.
  realMs: number;
  /// There is no keyframe in the removed stretch before it, so that stretch
  /// stays.
  gapStays: boolean;
}

/// Parts that touch are one: nothing is removed between them.
export function joinTouching(parts: readonly Range[]): Range[] {
  const joined: Range[] = [];
  for (const { startMs, endMs } of parts) {
    const last = joined.at(-1);
    if (last && startMs <= last.endMs) last.endMs = Math.max(last.endMs, endMs);
    else joined.push({ startMs, endMs });
  }
  return joined;
}

/// The parts that will start noticeably earlier. `keyframes` gives the one
/// before each start, as far as they are known.
export function fastStarts(
  parts: readonly Range[],
  keyframes: ReadonlyMap<number, number>,
): FastStart[] {
  return joinTouching(parts).flatMap(({ startMs }, index, joined) => {
    const realMs = keyframes.get(startMs);
    if (realMs === undefined || startMs - realMs < NOTICEABLE_MS) return [];
    const previous = joined[index - 1];
    const gapStays = !!previous && realMs <= previous.endMs + 1;
    return [{ startMs, realMs: gapStays ? previous.endMs : realMs, gapStays }];
  });
}

/// How long the result of a fast cut lasts.
export function fastDuration(
  parts: readonly Range[],
  keyframes: ReadonlyMap<number, number>,
): number {
  const early = fastStarts(parts, keyframes).reduce(
    (sum, { startMs, realMs }) => sum + startMs - realMs,
    0,
  );
  return duration(parts) + early;
}

export function duration(parts: readonly Range[]): number {
  return parts.reduce((sum, { startMs, endMs }) => sum + endMs - startMs, 0);
}
