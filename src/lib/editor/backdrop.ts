import { pxToTime, type Scale } from "./scale";

/// What the timeline can show behind the parts. No DOM in here.

export interface TimelineFrame {
  atMs: number;
  /// Missing until it has been made.
  url: string | null;
}

export interface TimelineSound {
  /// How long each peak lasts.
  peakMs: number;
  /// From 0 to 255.
  peaks: ArrayLike<number>;
}

export interface Tile {
  /// The same while the view moves, so that pictures do not blink.
  index: number;
  left: number;
  url: string | null;
}

/// Pictures side by side over the visible stretch, each the closest one to
/// its middle.
export function tiles(scale: Scale, frames: TimelineFrame[], tilePx: number): Tile[] {
  const { view, widthPx } = scale;
  const available = frames.filter((frame) => frame.url);
  if (available.length === 0 || widthPx <= 0) return [];
  const scrolledPx = (view.startMs / view.spanMs) * widthPx;
  const first = Math.floor(scrolledPx / tilePx);
  const count = Math.ceil((scrolledPx + widthPx) / tilePx) - first;
  return Array.from({ length: count }, (_, i) => {
    const left = (first + i) * tilePx - scrolledPx;
    const url = closest(available, pxToTime(scale, left + tilePx / 2)).url;
    return { index: first + i, left, url };
  });
}

function closest(frames: TimelineFrame[], ms: number): TimelineFrame {
  return frames.reduce((best, frame) =>
    Math.abs(frame.atMs - ms) < Math.abs(best.atMs - ms) ? frame : best,
  );
}

/// The loudest moment under each pixel, from 0 to 1. Quiet sounds are raised,
/// as ears do: speech would barely show otherwise.
export function levels(scale: Scale, sound: TimelineSound): number[] {
  return Array.from({ length: Math.max(0, Math.floor(scale.widthPx)) }, (_, x) => {
    const from = Math.floor(pxToTime(scale, x) / sound.peakMs);
    const to = Math.max(from + 1, Math.ceil(pxToTime(scale, x + 1) / sound.peakMs));
    let loudest = 0;
    for (let i = Math.max(0, from); i < Math.min(to, sound.peaks.length); i++) {
      loudest = Math.max(loudest, sound.peaks[i]);
    }
    return Math.sqrt(loudest / 255);
  });
}
