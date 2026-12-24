import { describe, expect, it } from "vitest";

import { centerOn, fitView, minSpan, panBy, pxToTime, reveal, rulerTicks, timeToPx, zoomAt, type Scale } from "./scale";

const DURATION = 7_200_000;
const FPS = 25;
const scale = (startMs = 0, spanMs = DURATION, widthPx = 1_200): Scale => ({
  view: { startMs, spanMs },
  widthPx,
  durationMs: DURATION,
  fps: FPS,
});

describe("time and pixels", () => {
  it("map the visible stretch onto the width", () => {
    const s = scale(1_000, 6_000, 600);
    expect(timeToPx(s, 1_000)).toBe(0);
    expect(timeToPx(s, 4_000)).toBe(300);
    expect(pxToTime(s, 600)).toBe(7_000);
  });

  it("survive a track that has no width yet", () => {
    expect(pxToTime(scale(500, 6_000, 0), 40)).toBe(500);
  });
});

describe("zoomAt", () => {
  it("keeps the time under the pointer where it is", () => {
    const before = scale();
    const at = pxToTime(before, 900);
    const after = { ...before, view: zoomAt(before, 1 / 8, at) };
    expect(after.view.spanMs).toBe(900_000);
    expect(timeToPx(after, at)).toBeCloseTo(900, 6);
  });

  it("never shows more than the video", () => {
    expect(zoomAt(scale(3_000_000, 6_000_000), 50, 4_000_000)).toEqual(fitView(DURATION));
    const nearEnd = zoomAt(scale(7_000_000, 200_000), 4, 7_000_000);
    expect(nearEnd.startMs + nearEnd.spanMs).toBeLessThanOrEqual(DURATION);
  });

  it("gets close enough to aim at one frame of a two hour video", () => {
    const before = scale();
    const after = { ...before, view: zoomAt(before, 0, 3_600_000) };
    expect(after.view.spanMs).toBe(minSpan(before));
    expect(timeToPx(after, 3_600_040) - timeToPx(after, 3_600_000)).toBeCloseTo(24, 6);
  });

  it("does not ask for more than a short video has", () => {
    const short: Scale = { view: { startMs: 0, spanMs: 400 }, widthPx: 1_200, durationMs: 400, fps: 25 };
    expect(zoomAt(short, 0.1, 200)).toEqual({ startMs: 0, spanMs: 400 });
  });
});

describe("moving the view", () => {
  it("stops at both ends", () => {
    expect(panBy(scale(1_000, 10_000), -5_000).startMs).toBe(0);
    expect(panBy(scale(7_185_000, 10_000), 50_000).startMs).toBe(7_190_000);
  });

  it("centers on a time", () => {
    expect(centerOn(scale(0, 10_000), 60_000)).toEqual({ startMs: 55_000, spanMs: 10_000 });
  });

  it("only moves to reveal what is out of sight", () => {
    const s = scale(10_000, 10_000);
    expect(reveal(s, 15_000)).toBe(s.view);
    const moved = reveal(s, 25_000);
    expect(moved.startMs).toBeLessThan(25_000);
    expect(moved.startMs + moved.spanMs).toBeGreaterThan(25_000);
  });
});

describe("rulerTicks", () => {
  it("labels a two hour video every ten minutes", () => {
    const ticks = rulerTicks(scale()).filter((tick) => tick.label);
    expect(ticks.map((tick) => tick.label).slice(0, 3)).toEqual(["0:00:00", "0:10:00", "0:20:00"]);
  });

  it("adds decimals once seconds are not enough", () => {
    const labels = rulerTicks(scale(5_025_000, 1_000)).flatMap((tick) => tick.label ?? []);
    expect(labels.slice(0, 2)).toEqual(["1:23:45.0", "1:23:45.1"]);
  });

  it("never crowds the labels nor draws a flood of marks", () => {
    for (let span = DURATION; span > 2_000; span *= 0.7) {
      const s = scale(1_234_567, Math.min(span, DURATION - 1_234_567));
      const ticks = rulerTicks(s);
      const labels = ticks.filter((tick) => tick.label);
      expect(ticks.length).toBeLessThan(100);
      for (let i = 1; i < labels.length; i += 1) {
        expect(timeToPx(s, labels[i].ms) - timeToPx(s, labels[i - 1].ms)).toBeGreaterThanOrEqual(80);
      }
    }
  });
});
