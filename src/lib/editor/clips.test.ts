import { describe, expect, it } from "vitest";

import {
  addClip,
  clipLanes,
  clipsDuration,
  createClips,
  duplicateClip,
  moveClip,
  moveClipEdge,
  removeClip,
  renameClip,
  templateName,
  type Clips,
} from "./clips";

const clips = (...times: [number, number][]) =>
  createClips(times.map(([startMs, endMs]) => ({ startMs, endMs })), 60_000);
const times = (list: Clips) => list.map(({ startMs, endMs }) => [startMs, endMs]);
const ids = (list: Clips) => list.map(({ id }) => id);

describe("a list of clips", () => {
  it("keeps its order and what overlaps", () => {
    const list = clips([30_000, 40_000], [5000, 35_000], [50_000, 99_000]);
    expect(times(list)).toEqual([[30_000, 40_000], [5000, 35_000], [50_000, 60_000]]);
    expect(times(addClip(list, { startMs: 0, endMs: 6000 })).at(-1)).toEqual([0, 6000]);
    expect(addClip(list, { startMs: 0, endMs: 50 })).toBe(list);
  });

  it("puts a copy next to the original, without its name", () => {
    const named = renameClip(clips([0, 1000], [2000, 3000]), 1, " goal ");
    expect(named[0].name).toBe("goal");
    const list = duplicateClip(named, 1);
    expect(times(list)).toEqual([[0, 1000], [0, 1000], [2000, 3000]]);
    expect(list[1].name).toBeUndefined();
    expect(new Set(ids(list)).size).toBe(3);
  });

  it("changes its order, and says when there was nothing to do", () => {
    const list = clips([0, 1000], [2000, 3000], [4000, 5000]);
    expect(ids(moveClip(list, 3, 0))).toEqual([3, 1, 2]);
    expect(ids(moveClip(list, 1, 9))).toEqual([2, 3, 1]);
    expect(moveClip(list, 1, -1)).toBe(list);
    expect(removeClip(list, 7)).toBe(list);
    expect(renameClip(list, 1, "  ")).toBe(list);
  });

  it("lets an edge go over other clips, but not past its own end", () => {
    const list = clips([10_000, 20_000], [15_000, 30_000]);
    expect(times(moveClipEdge(list, 1, "end", 28_000, 60_000))[0]).toEqual([10_000, 28_000]);
    expect(times(moveClipEdge(list, 1, "start", 25_000, 60_000))[0]).toEqual([19_900, 20_000]);
    expect(times(moveClipEdge(list, 2, "end", 99_000, 60_000))[1]).toEqual([15_000, 60_000]);
  });
});

describe("the names of clips", () => {
  it("come from the template and their position", () => {
    expect(templateName("{video}_{n}", "match", 3)).toBe("match_03");
    expect(templateName("{n} - goals $&", "match", 12)).toBe("12 - goals $&");
    expect(templateName("goal", "match", 1)).toBe("goal_01");
    expect(templateName(" ", "match", 1)).toBe("match_01");
  });
});

describe("clips on the timeline", () => {
  it("share a row unless they overlap", () => {
    const { lanes, count } = clipLanes(clips([30_000, 40_000], [5000, 35_000], [40_000, 50_000]));
    expect(count).toBe(2);
    expect([1, 2, 3].map((id) => lanes.get(id))).toEqual([1, 0, 0]);
    expect(clipLanes([]).count).toBe(1);
  });
});

describe("how long clips last", () => {
  const keyframes = new Map([[12_000, 10_000], [15_000, 10_000]]);
  const list = clips([12_000, 15_000], [15_000, 20_000], [12_000, 13_000]);

  it("counts what a fast cut adds to each one", () => {
    expect(clipsDuration(list, false, null)).toBe(9000);
    expect(clipsDuration(list, false, keyframes)).toBe(5000 + 10_000 + 3000);
  });

  it("adds nothing between two that follow each other in one video", () => {
    expect(clipsDuration(list, true, keyframes)).toBe(10_000 + 3000);
  });
});
