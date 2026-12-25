import { describe, expect, it } from "vitest";
import { gridWindow } from "./gridWindow";

/// Five columns of 100 with 10 between them; 1000 rows of 60.
const layout = { count: 5000, width: 540, minTileWidth: 100, tileHeight: 50, gap: 10 };

describe("gridWindow", () => {
  it("renders the first screen and a little more", () => {
    expect(gridWindow(layout, 0, 300)).toEqual({
      columns: 5,
      start: 0,
      end: 35,
      offset: 0,
      height: 59_990,
    });
  });

  it("follows the scroll", () => {
    const { start, end, offset } = gridWindow(layout, 6000, 6300);
    expect([start, end, offset]).toEqual([490, 535, 5880]);
  });

  it("stops at the last item", () => {
    const { end } = gridWindow({ ...layout, count: 4998 }, 59_700, 60_000);
    expect(end).toBe(4998);
  });

  it("renders nothing while it is far from the screen", () => {
    const { start, end } = gridWindow(layout, -5000, -4000);
    expect(end - start).toBe(0);
  });

  it("keeps one column when there is no room for it", () => {
    expect(gridWindow({ ...layout, width: 0 }, 0, 100).columns).toBe(1);
  });

  it("is empty without items", () => {
    expect(gridWindow({ ...layout, count: 0 }, 0, 100)).toMatchObject({ start: 0, end: 0, height: 0 });
  });
});
