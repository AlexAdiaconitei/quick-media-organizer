import { describe, expect, it } from "vitest";

import { folderRows } from "./folderTree";

const none = { favorites: [], recent: [], existing: [], closed: new Set(), opened: new Set() } as const;
const shown = (options: Partial<Parameters<typeof folderRows>[0]>) =>
  folderRows({ ...none, closed: new Set(), opened: new Set(), ...options }).map(
    ({ folder, group, level, digit }) => `${level} ${folder ?? group}${digit ? ` [${digit}]` : ""}`,
  );

describe("the folder panel", () => {
  it("numbers the first nine favorites", () => {
    const favorites = Array.from({ length: 10 }, (_, index) => `f${index + 1}`);
    const rows = folderRows({ ...none, favorites, closed: new Set(), opened: new Set() });
    expect(rows.slice(1, 11).map(({ digit }) => digit)).toEqual([1, 2, 3, 4, 5, 6, 7, 8, 9, null]);
  });

  it("shows what is inside a folder only once it is opened", () => {
    const existing = ["trips/2024", "trips", "img 10", "img 2"];
    expect(shown({ existing })).toEqual(["1 favorites", "1 all", "2 img 2", "2 img 10", "2 trips"]);
    expect(shown({ existing, opened: new Set(["all:trips"]) }).slice(-2)).toEqual([
      "2 trips",
      "3 trips/2024",
    ]);
  });

  it("has a line for a folder that is only known by what it contains", () => {
    expect(shown({ existing: ["a/b"] })).toContain("2 a");
  });

  it("keeps apart the same folder in several groups", () => {
    const rows = folderRows({
      favorites: ["a"],
      recent: ["a"],
      existing: ["a"],
      closed: new Set(["recent"]),
      opened: new Set(),
    });
    expect(rows.map(({ id }) => id)).toEqual(["favorites", "favorites:a", "recent", "all", "all:a"]);
  });
});
