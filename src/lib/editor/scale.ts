import { formatClock } from "./time";

/// The stretch of video on screen.
export interface View {
  startMs: number;
  spanMs: number;
}

export interface Scale {
  view: View;
  widthPx: number;
  durationMs: number;
  fps: number;
}

export interface Tick {
  ms: number;
  /// Only the main marks carry one.
  label?: string;
}

/// Width of a frame at the closest zoom: enough to aim at one by hand.
const MAX_FRAME_PX = 24;
const MIN_LABEL_PX = 80;

const SECOND = 1000;
const MINUTE = 60 * SECOND;
const HOUR = 60 * MINUTE;

/// Distance between labels, and how many marks divide it.
const STEPS: [number, number][] = [
  [10, 1],
  [20, 2],
  [50, 5],
  [100, 5],
  [200, 4],
  [500, 5],
  [SECOND, 5],
  [2 * SECOND, 4],
  [5 * SECOND, 5],
  [10 * SECOND, 5],
  [15 * SECOND, 3],
  [30 * SECOND, 3],
  [MINUTE, 4],
  [2 * MINUTE, 4],
  [5 * MINUTE, 5],
  [10 * MINUTE, 5],
  [15 * MINUTE, 3],
  [30 * MINUTE, 3],
  [HOUR, 4],
  [2 * HOUR, 4],
  [6 * HOUR, 6],
];

export function timeToPx({ view, widthPx }: Scale, ms: number): number {
  return ((ms - view.startMs) / view.spanMs) * widthPx;
}

export function pxToTime({ view, widthPx }: Scale, px: number): number {
  return widthPx > 0 ? view.startMs + (px / widthPx) * view.spanMs : view.startMs;
}

export function fitView(durationMs: number): View {
  return { startMs: 0, spanMs: Math.max(1, durationMs) };
}

export function minSpan({ widthPx, durationMs, fps }: Scale): number {
  return Math.min(Math.max(1, durationMs), (Math.max(1, widthPx) / MAX_FRAME_PX) * (1000 / fps));
}

function clamp(scale: Scale, startMs: number, spanMs: number): View {
  const span = Math.min(Math.max(spanMs, minSpan(scale)), Math.max(1, scale.durationMs));
  return { startMs: Math.min(Math.max(0, startMs), Math.max(0, scale.durationMs - span)), spanMs: span };
}

/// Changes the visible span by a factor, leaving `anchorMs` where it is on
/// screen. Below 1 it zooms in.
export function zoomAt(scale: Scale, factor: number, anchorMs: number): View {
  const { startMs, spanMs } = scale.view;
  const span = clamp(scale, startMs, spanMs * factor).spanMs;
  return clamp(scale, anchorMs - ((anchorMs - startMs) / spanMs) * span, span);
}

export function panBy(scale: Scale, deltaMs: number): View {
  return clamp(scale, scale.view.startMs + deltaMs, scale.view.spanMs);
}

export function centerOn(scale: Scale, ms: number): View {
  return clamp(scale, ms - scale.view.spanMs / 2, scale.view.spanMs);
}

/// Brings a time into view. Leaves the view alone when it already is.
export function reveal(scale: Scale, ms: number): View {
  const { startMs, spanMs } = scale.view;
  if (ms >= startMs && ms <= startMs + spanMs) return scale.view;
  // A little context on the side it came from.
  return clamp(scale, ms - spanMs * (ms < startMs ? 0.9 : 0.1), spanMs);
}

export function rulerTicks(scale: Scale): Tick[] {
  const { view, widthPx, durationMs } = scale;
  if (widthPx <= 0) return [];
  const msPerPx = view.spanMs / widthPx;
  const [step, parts] = STEPS.find(([ms]) => ms / msPerPx >= MIN_LABEL_PX) ?? STEPS[STEPS.length - 1];
  const decimals = step >= SECOND ? 0 : step >= 100 ? 1 : 2;
  const minor = step / parts;
  const end = Math.min(durationMs, view.startMs + view.spanMs);

  const ticks: Tick[] = [];
  // From the label before the view, whose text may still reach into it.
  for (let i = Math.floor(view.startMs / step) * parts; i * minor <= end; i += 1) {
    const ms = i * minor;
    ticks.push(i % parts === 0 ? { ms, label: formatClock(ms, decimals) } : { ms });
  }
  return ticks;
}
