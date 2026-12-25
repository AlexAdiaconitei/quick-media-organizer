import { describe, expect, it } from "vitest";
import { GridLayout, tileWidthFor, type GridOptions } from "./gridLayout";

/// Five columns of 100 with 10 between them. Each row takes 75 + 25 + 10.
const options: GridOptions = {
  sections: [5000],
  width: 540,
  minTileWidth: 100,
  captionHeight: 25,
  gap: 10,
  headerHeight: 0,
};
const layout = (extra: Partial<GridOptions> = {}) => new GridLayout({ ...options, ...extra });
/// Three days: 7, 2 and 6 files, under headers of 40.
const days = layout({ sections: [7, 2, 6], headerHeight: 40 });

describe("what exists of the grid", () => {
  it("is the screen and a little more", () => {
    expect(layout().window(0, 300)).toEqual([{ section: 0, top: 0, start: 0, end: 25, offset: 0 }]);
    expect(layout().height).toBe(1000 * 110 - 10);
  });

  it("follows the scroll", () => {
    const [{ start, end, offset }] = layout().window(11_000, 11_300);
    expect([start, end, offset]).toEqual([490, 525, 10_780]);
  });

  it("stops at the last item", () => {
    const [{ end }] = layout({ sections: [4998] }).window(109_700, 110_000);
    expect(end).toBe(4998);
  });

  it("is nothing while it is far from the screen, or empty", () => {
    expect(layout().window(-5000, -4000)).toEqual([]);
    expect(layout({ sections: [] }).window(0, 300)).toEqual([]);
    expect(layout({ sections: [] }).height).toBe(0);
  });

  it("leaves room for the header of each section", () => {
    expect(days.window(0, 2000).map(({ top, start, end }) => [top, start, end])).toEqual([
      [0, 0, 7],
      [260, 7, 9],
      [410, 9, 15],
    ]);
    expect(days.placeOf(7)).toEqual({ left: 0, top: 300, width: 100, height: 100 });
  });

  it("never has 300 tiles, however large the screen and small the tiles", () => {
    const captionHeight = 40;
    const gap = 10;
    for (const [width, height] of [[900, 600], [1920, 1080], [3840, 2160], [7680, 4320]]) {
      const minTileWidth = tileWidthFor(110, { width, height }, { captionHeight, gap });
      const grid = layout({ width, minTileWidth, captionHeight, gap });
      for (const top of [0, 5000, 5077, 5133]) {
        const tiles = grid.window(top, top + height).reduce((sum, { start, end }) => sum + end - start, 0);
        expect(tiles, `${width}×${height}`).toBeLessThan(300);
      }
    }
    expect(tileWidthFor(110, { width: 1320, height: 900 }, { captionHeight, gap })).toBe(110);
  });

  it("keeps one column when there is no room for it", () => {
    expect(layout({ width: 0 }).columns).toBe(1);
  });
});

describe("moving with the keyboard", () => {
  const from = (index: number, step: Parameters<GridLayout["step"]>[1]) => days.step(index, step, 330);

  it("keeps the column from one section to the next", () => {
    expect(from(1, "down")).toBe(6);
    expect(from(6, "down")).toBe(8);
    expect(from(8, "down")).toBe(10);
    expect(from(10, "up")).toBe(8);
  });

  it("goes to the last item of a shorter row", () => {
    expect(from(4, "down")).toBe(6);
    expect(from(13, "up")).toBe(8);
  });

  it("stays at the ends", () => {
    expect(from(0, "previous")).toBe(0);
    expect(from(3, "up")).toBe(3);
    expect(from(14, "next")).toBe(14);
    expect(from(14, "down")).toBe(14);
    expect(from(9, "first")).toBe(0);
    expect(from(0, "last")).toBe(14);
  });

  it("moves by the rows that fit on the screen", () => {
    expect(from(1, "pageDown")).toBe(10);
    expect(from(10, "pageUp")).toBe(1);
    expect(from(10, "pageDown")).toBe(14);
  });
});

describe("a selection box", () => {
  it("takes every tile it touches, in any section", () => {
    expect(days.within({ left: 105, top: 60, width: 60, height: 260 })).toEqual([1, 6, 8]);
  });

  it("takes none between tiles", () => {
    expect(days.within({ left: 101, top: 45, width: 8, height: 90 })).toEqual([]);
  });
});

it("knows the first item from a height on", () => {
  expect([0, 41, 151, 255, 301, 1000].map((top) => days.firstFrom(top))).toEqual([0, 5, 7, 7, 9, 14]);
});
