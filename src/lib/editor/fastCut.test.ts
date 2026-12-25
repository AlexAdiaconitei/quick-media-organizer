import { describe, expect, it } from "vitest";

import { fastDuration, fastStarts, joinTouching } from "./fastCut";

const parts = (...times: [number, number][]) =>
  times.map(([startMs, endMs]) => ({ startMs, endMs }));
/// A keyframe every 10 s.
const every10s = (...starts: number[]) =>
  new Map(starts.map((ms) => [ms, Math.floor(ms / 10_000) * 10_000]));

describe("joining parts that touch", () => {
  it("makes one of what a split left behind", () => {
    expect(joinTouching(parts([0, 5000], [5000, 9000], [12_000, 15_000]))).toEqual(
      parts([0, 9000], [12_000, 15_000]),
    );
  });
});

describe("where a fast cut starts", () => {
  it("is the keyframe before each part", () => {
    expect(fastStarts(parts([11_800, 30_000], [60_000, 70_000]), every10s(11_800, 60_000))).toEqual([
      { startMs: 11_800, realMs: 10_000, gapStays: false },
    ]);
  });

  it("does not matter in the middle of what stays", () => {
    const split = parts([0, 15_000], [15_000, 30_000]);
    expect(fastStarts(split, every10s(0, 15_000))).toEqual([]);
  });

  it("is the end of the part before when no keyframe was removed", () => {
    const close = parts([0, 12_000], [15_000, 30_000]);
    expect(fastStarts(close, every10s(0, 15_000))).toEqual([
      { startMs: 15_000, realMs: 12_000, gapStays: true },
    ]);
    expect(fastDuration(close, every10s(0, 15_000))).toBe(30_000);
  });

  it("is unknown until the keyframe is", () => {
    expect(fastStarts(parts([11_800, 30_000]), new Map())).toEqual([]);
    expect(fastDuration(parts([11_800, 30_000]), new Map())).toBe(18_200);
  });

  it("makes the result longer", () => {
    const cut = parts([11_800, 30_000], [64_000, 70_000]);
    expect(fastDuration(cut, every10s(11_800, 64_000))).toBe(18_200 + 6000 + 1800 + 4000);
  });
});
