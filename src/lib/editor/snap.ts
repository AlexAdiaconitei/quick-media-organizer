export type SnapKind = "playhead" | "edge" | "keyframe";

export interface SnapTargets {
  /// Null when the playhead itself is what moves.
  playheadMs: number | null;
  edges: readonly number[];
  /// In ascending order; a long video has thousands.
  keyframes: readonly number[];
}

export interface Snap {
  ms: number;
  kind: SnapKind;
}

export function nearest(sorted: readonly number[], ms: number): number | null {
  if (sorted.length === 0) return null;
  let low = 0;
  let high = sorted.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if (sorted[middle] < ms) low = middle + 1;
    else high = middle;
  }
  const after = sorted[Math.min(low, sorted.length - 1)];
  const before = sorted[Math.max(low - 1, 0)];
  return ms - before <= after - ms ? before : after;
}

/// The target within reach of a time, if any. On a tie the playhead wins, then
/// the edges: both were placed by hand.
export function snapTime(ms: number, targets: SnapTargets, reachMs: number): Snap | null {
  const candidates: Snap[] = [];
  if (targets.playheadMs !== null) candidates.push({ ms: targets.playheadMs, kind: "playhead" });
  for (const edge of targets.edges) candidates.push({ ms: edge, kind: "edge" });
  const keyframe = nearest(targets.keyframes, ms);
  if (keyframe !== null) candidates.push({ ms: keyframe, kind: "keyframe" });

  let best: Snap | null = null;
  let distance = reachMs;
  for (const candidate of candidates) {
    const away = Math.abs(candidate.ms - ms);
    if (away < distance || (!best && away === distance)) {
      best = candidate;
      distance = away;
    }
  }
  return best;
}
