import { expect, it } from "vitest";

import { levels, tiles } from "./backdrop";

const scale = (startMs: number, spanMs: number, widthPx = 400) => ({
  view: { startMs, spanMs },
  widthPx,
  durationMs: 1000,
  fps: 25,
});
const frames = [100, 300, 500, 700, 900].map((atMs) => ({ atMs, url: `${atMs}` }));

it("covers the view with the closest pictures", () => {
  const shown = tiles(scale(0, 1000), frames, 100);
  expect(shown.map((tile) => tile.left)).toEqual([0, 100, 200, 300]);
  expect(shown.map((tile) => tile.url)).toEqual(["100", "300", "700", "900"]);
});

it("keeps each picture in its place while the view moves", () => {
  const shown = tiles(scale(125, 500), frames, 100);
  expect(shown.map((tile) => [tile.index, tile.left])).toEqual([[1, 0], [2, 100], [3, 200], [4, 300]]);
  const moved = tiles(scale(150, 500), frames, 100);
  expect(moved.map((tile) => tile.index)).toEqual([1, 2, 3, 4, 5]);
  expect(moved[0].left).toBeCloseTo(-20);
});

it("uses the pictures there are until the rest arrive", () => {
  const some = frames.map((frame, i) => (i === 2 ? frame : { ...frame, url: null }));
  expect(new Set(tiles(scale(0, 1000), some, 100).map((tile) => tile.url))).toEqual(new Set(["500"]));
  expect(tiles(scale(0, 1000), [{ atMs: 1, url: null }], 100)).toEqual([]);
});

it("shows the loudest sound under each pixel", () => {
  const sound = { peakMs: 250, peaks: [0, 255, 0, 64] };
  expect(levels(scale(0, 1000, 2), sound)).toEqual([1, Math.sqrt(64 / 255)]);
  expect(levels(scale(250, 250, 3), sound)).toEqual([1, 1, 1]);
  expect(levels(scale(900, 1000, 1), { peakMs: 250, peaks: [] })).toEqual([0]);
});
