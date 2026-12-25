import { describe, expect, it } from "vitest";

import {
  filterWorkspaces,
  formatCount,
  lastWorkspace,
  openedLabel,
  sortWorkspaces,
  workspaceProgress,
} from "./home";
import type { WorkspaceInfo } from "./types";

const folder = (name: string, extra: Partial<WorkspaceInfo> = {}): WorkspaceInfo => ({
  id: name,
  name,
  path: `D:\\Fotos\\${name}`,
  pinned: false,
  availability: "available",
  ...extra,
});
const names = (folders: WorkspaceInfo[]) => folders.map(({ name }) => name);

const old = folder("old", { last_opened_at: "2026-01-01T10:00:00.000Z", pinned: true });
const recent = folder("recent", { last_opened_at: "2026-12-20T10:00:00.000Z" });
const never = folder("never");

describe("the list", () => {
  it("has pinned folders first and then the last ones opened", () => {
    expect(names(sortWorkspaces([never, recent, old]))).toEqual(["old", "recent", "never"]);
  });

  it("starts on the last one opened, even below a pinned one", () => {
    expect(lastWorkspace([old, recent, never])).toBe(recent);
    expect(lastWorkspace([never, folder("other")])).toBe(never);
    expect(lastWorkspace([])).toBeUndefined();
  });

  it("is searched by name and path, without accents or case", () => {
    const party = folder("Cumpleaños Álex", { path: "E:\\Cámara\\2024" });
    expect(filterWorkspaces([party, recent], "alex CAMARA")).toEqual([party]);
    expect(filterWorkspaces([party, recent], "fotos")).toEqual([recent]);
    expect(filterWorkspaces([party, recent], "  ")).toEqual([party, recent]);
  });
});

describe("progress", () => {
  const summary = (total: number, pending: number, gone = 0) => ({
    summary: { total, pending, stats: { renamed: 0, trashed: gone, moved: 0, skipped: 0 } },
  });

  it("counts what left the folder as done", () => {
    expect(workspaceProgress(folder("a", summary(60, 50, 40)))).toEqual({
      pending: 50,
      total: 100,
      percent: 50,
      finished: false,
    });
  });

  it("is finished with nothing left, also in an emptied folder", () => {
    expect(workspaceProgress(folder("a", summary(0, 0)))).toMatchObject({
      percent: 100,
      finished: true,
    });
  });

  it("is not known before opening it", () => {
    expect(workspaceProgress(never)).toBeNull();
  });
});

describe("the last time it was opened", () => {
  const now = new Date(2026, 11, 25, 9, 0);
  const opened = (date: Date) => folder("a", { last_opened_at: date.toISOString() });

  it("goes by the day on the calendar, not by hours", () => {
    const lastNight = opened(new Date(2026, 11, 24, 23, 50));
    expect(openedLabel("en", lastNight, now)).toBe("Opened yesterday");
    expect(openedLabel("es", lastNight, now)).toBe("Abierta ayer");
    expect(openedLabel("en", opened(new Date(2026, 11, 25, 8, 5)), now)).toMatch(
      /^Opened today at 8:05/,
    );
  });

  it("becomes a date after a month", () => {
    expect(openedLabel("es", opened(new Date(2026, 5, 3)), now)).toBe("Abierta 3 jun 2026");
  });

  it("copes with a folder never opened or a damaged date", () => {
    expect(openedLabel("en", never, now)).toBe("Not opened yet");
    expect(openedLabel("en", folder("a", { last_opened_at: "?" }), now)).toBe("Not opened yet");
  });
});

it("groups thousands in both languages", () => {
  expect(formatCount("en", 2410)).toBe("2,410");
  expect(formatCount("es", 2410)).toBe("2.410");
});
