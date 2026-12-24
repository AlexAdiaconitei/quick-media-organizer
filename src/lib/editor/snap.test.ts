import { describe, expect, it } from "vitest";

import { nearest, snapTime } from "./snap";

describe("nearest", () => {
  it("finds the closest value of a sorted list", () => {
    const list = [0, 10_000, 20_000];
    expect(nearest(list, -5)).toBe(0);
    expect(nearest(list, 14_999)).toBe(10_000);
    expect(nearest(list, 15_001)).toBe(20_000);
    expect(nearest(list, 99_999)).toBe(20_000);
    expect(nearest([], 5)).toBeNull();
  });
});

describe("snapTime", () => {
  const targets = { playheadMs: 5_000, edges: [2_000, 8_000], keyframes: [0, 4_900, 10_000] };

  it("goes to the closest target within reach and says what it is", () => {
    expect(snapTime(5_030, targets, 100)).toEqual({ ms: 5_000, kind: "playhead" });
    expect(snapTime(7_950, targets, 100)).toEqual({ ms: 8_000, kind: "edge" });
    expect(snapTime(4_920, targets, 100)).toEqual({ ms: 4_900, kind: "keyframe" });
  });

  it("leaves the time alone when nothing is close", () => {
    expect(snapTime(6_500, targets, 100)).toBeNull();
  });

  it("prefers the playhead over a keyframe at the same distance", () => {
    expect(snapTime(4_950, targets, 100)?.kind).toBe("playhead");
  });
});
