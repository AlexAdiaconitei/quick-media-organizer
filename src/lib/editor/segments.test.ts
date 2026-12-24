import { describe, expect, it } from "vitest";

import {
  complement,
  createSegments,
  joinWithNext,
  moveEdge,
  removeRange,
  removeSegment,
  restoreAt,
  splitAt,
  type Segment,
} from "./segments";

const DURATION = 7_200_000;
const ranges = (segments: readonly Segment[]) => segments.map((s) => [s.startMs, s.endMs]);
const make = (...list: [number, number][]) =>
  createSegments(
    list.map(([startMs, endMs]) => ({ startMs, endMs })),
    DURATION,
  );
/// 50 parts of 100 s with 44 s removed after each one.
const fifty = () =>
  make(...Array.from({ length: 50 }, (_, i): [number, number] => [i * 144_000, i * 144_000 + 100_000]));

describe("createSegments", () => {
  it("sorts, clips to the video and joins what overlaps", () => {
    expect(ranges(make([5_000, 9_000], [0, 2_000], [1_000, 3_000], [7_199_000, 9_999_999]))).toEqual([
      [0, 3_000],
      [5_000, 9_000],
      [7_199_000, DURATION],
    ]);
  });

  it("keeps parts that only touch, since that is what a split leaves", () => {
    expect(ranges(make([0, 1_000], [1_000, 2_000]))).toEqual([[0, 1_000], [1_000, 2_000]]);
  });

  it("drops empty, reversed and too short ranges", () => {
    expect(ranges(make([10, 10], [500, 400], [1_000, 1_050], [2_000, 2_100]))).toEqual([[2_000, 2_100]]);
  });
});

describe("splitAt", () => {
  it("cuts a part in two without losing any time", () => {
    const before = make([0, 10_000]);
    const after = splitAt(before, 4_000);
    expect(ranges(after)).toEqual([[0, 4_000], [4_000, 10_000]]);
    expect(after[0].id).toBe(before[0].id);
    expect(after[1].id).not.toBe(before[0].id);
  });

  it.each([0, 99, 9_901, 10_000, 12_000])("does nothing at %d, which leaves no valid part", (at) => {
    const before = make([0, 10_000], [15_000, 20_000]);
    expect(splitAt(before, at)).toBe(before);
  });

  it("accepts a cut that leaves exactly the minimum", () => {
    expect(ranges(splitAt(make([0, 10_000]), 100))).toEqual([[0, 100], [100, 10_000]]);
  });

  it("never repeats an id over 50 parts", () => {
    let segments = make([0, DURATION]);
    for (let i = 1; i < 50; i += 1) segments = splitAt(segments, i * 144_000);
    expect(segments).toHaveLength(50);
    expect(new Set(segments.map((s) => s.id)).size).toBe(50);
    expect(complement(segments, DURATION)).toEqual([]);
  });
});

describe("removing", () => {
  it("takes out one part", () => {
    const before = make([0, 1_000], [2_000, 3_000]);
    expect(ranges(removeSegment(before, before[0].id))).toEqual([[2_000, 3_000]]);
    expect(removeSegment(before, 999)).toBe(before);
  });

  it("takes a range out of the middle of a part", () => {
    expect(ranges(removeRange(make([0, 10_000]), 3_000, 6_000))).toEqual([[0, 3_000], [6_000, 10_000]]);
  });

  it("takes a range that spans several parts", () => {
    expect(ranges(removeRange(make([0, 4_000], [5_000, 6_000], [7_000, 9_000]), 3_000, 8_000))).toEqual([
      [0, 3_000],
      [8_000, 9_000],
    ]);
  });

  it("does not leave a sliver shorter than the minimum", () => {
    expect(ranges(removeRange(make([0, 10_000]), 40, 6_000))).toEqual([[6_000, 10_000]]);
  });

  it("does nothing over time already removed, or with an empty range", () => {
    const before = make([0, 1_000], [5_000, 6_000]);
    expect(removeRange(before, 2_000, 4_000)).toBe(before);
    expect(removeRange(before, 500, 500)).toBe(before);
  });
});

describe("joining and restoring", () => {
  it("joins a part with the next one, bringing back what was between them", () => {
    const before = make([0, 1_000], [2_000, 3_000], [4_000, 5_000]);
    expect(ranges(joinWithNext(before, before[0].id))).toEqual([[0, 3_000], [4_000, 5_000]]);
    expect(joinWithNext(before, before[2].id)).toBe(before);
  });

  it("restores a removed stretch into its neighbours", () => {
    expect(ranges(restoreAt(make([0, 1_000], [2_000, 3_000]), 1_500, DURATION))).toEqual([[0, 3_000]]);
  });

  it("restores the start, the end, and a video with nothing left", () => {
    expect(ranges(restoreAt(make([1_000, 2_000]), 0, 5_000))).toEqual([[0, 2_000]]);
    expect(ranges(restoreAt(make([1_000, 2_000]), 4_000, 5_000))).toEqual([[1_000, 5_000]]);
    expect(ranges(restoreAt([], 10, 5_000))).toEqual([[0, 5_000]]);
  });

  it("does nothing inside a kept part", () => {
    const before = make([0, 1_000]);
    expect(restoreAt(before, 500, DURATION)).toBe(before);
  });
});

describe("moveEdge", () => {
  const three = () => make([1_000, 2_000], [3_000, 4_000], [5_000, 6_000]);
  const move = (edge: "start" | "end", to: number) => {
    const before = three();
    return ranges(moveEdge(before, before[1].id, edge, to, DURATION))[1];
  };

  it("moves the edge it is given and nothing else", () => {
    const before = three();
    const after = moveEdge(before, before[1].id, "start", 3_300, DURATION);
    expect(ranges(after)).toEqual([[1_000, 2_000], [3_300, 4_000], [5_000, 6_000]]);
    expect(after[0]).toBe(before[0]);
  });

  it("stops at the neighbours instead of overlapping them", () => {
    expect(move("start", 0)).toEqual([2_000, 4_000]);
    expect(move("end", 9_000)).toEqual([3_000, 5_000]);
  });

  it("stops at the minimum length instead of crossing over", () => {
    expect(move("start", 9_000)).toEqual([3_900, 4_000]);
    expect(move("end", 0)).toEqual([3_000, 3_100]);
  });

  it("stops at the ends of the video", () => {
    const before = make([1_000, 2_000]);
    expect(ranges(moveEdge(before, before[0].id, "start", -50, DURATION))).toEqual([[0, 2_000]]);
    expect(ranges(moveEdge(before, before[0].id, "end", DURATION + 50, DURATION))).toEqual([[1_000, DURATION]]);
  });

  it("returns the same list when nothing changes", () => {
    const before = three();
    expect(moveEdge(before, before[1].id, "start", 3_000, DURATION)).toBe(before);
    expect(moveEdge(before, 999, "start", 0, DURATION)).toBe(before);
  });

  it("keeps 50 parts in order whatever edge is thrown wherever", () => {
    let segments: readonly Segment[] = fifty();
    let seed = 7;
    const random = (max: number) => {
      seed = (seed * 48_271) % 2_147_483_647;
      return seed % max;
    };
    for (let i = 0; i < 2_000; i += 1) {
      const target = segments[random(50)];
      segments = moveEdge(segments, target.id, random(2) ? "start" : "end", random(DURATION), DURATION);
    }
    expect(segments).toHaveLength(50);
    segments.forEach((segment, i) => {
      expect(segment.endMs - segment.startMs).toBeGreaterThanOrEqual(100);
      expect(segment.startMs).toBeGreaterThanOrEqual(i ? segments[i - 1].endMs : 0);
      expect(segment.endMs).toBeLessThanOrEqual(DURATION);
    });
  });
});

describe("complement", () => {
  it("lists what is removed", () => {
    expect(complement(make([1_000, 2_000], [2_000, 3_000], [4_000, 5_000]), 6_000)).toEqual([
      { startMs: 0, endMs: 1_000 },
      { startMs: 3_000, endMs: 4_000 },
      { startMs: 5_000, endMs: 6_000 },
    ]);
  });

  it("covers everything when nothing is kept, and nothing when all is", () => {
    expect(complement([], 6_000)).toEqual([{ startMs: 0, endMs: 6_000 }]);
    expect(complement(make([0, DURATION]), DURATION)).toEqual([]);
  });

  it("adds up to the whole video with 50 parts", () => {
    const length = (list: readonly { startMs: number; endMs: number }[]) =>
      list.reduce((sum, r) => sum + r.endMs - r.startMs, 0);
    const segments = fifty();
    const removed = complement(segments, DURATION);
    expect(removed).toHaveLength(50);
    expect(length(segments)).toBe(5_000_000);
    expect(length(removed)).toBe(2_200_000);
  });
});
