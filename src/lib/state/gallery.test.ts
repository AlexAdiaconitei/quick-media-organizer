import { beforeEach, describe, expect, it, vi } from "vitest";

const backend = vi.hoisted(() => ({
  calls: [] as { command: string; args?: Record<string, unknown> }[],
  answers: {} as Record<string, (args: Record<string, unknown>) => unknown>,
}));

vi.mock("../errorReporter", () => ({
  invokeLogged: async (command: string, args: Record<string, unknown> = {}) => {
    backend.calls.push({ command, args });
    return backend.answers[command]?.(args) ?? new Promise(() => {});
  },
  reportError: async () => {},
  getErrorLog: async () => [],
  getErrorLogPath: async () => "",
  initErrorReporting: () => {},
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {} }));

import { buildScreenshotWorkspaceState } from "../screenshotDemo";
import type { MediaItem } from "../types";
import { App } from "./app.svelte";
import type { MediaBrowser } from "./mediaBrowser.svelte";

const file = (file_name: string, size_bytes: number, is_video = false): MediaItem => ({
  id: `/album/${file_name}`,
  paths: [`/album/${file_name}`],
  file_name,
  extension: "jpg",
  exif_date: "2024-08-12 10:00:00",
  size_bytes,
  is_video,
  kind: "single",
});
const FILES = [
  file("IMG_1.jpg", 50),
  file("IMG_2.jpg", 40),
  file("IMG_10.jpg", 30),
  file("clip.mp4", 20, true),
  file("other.jpg", 10),
];

let app: App;
let browser: MediaBrowser;
const stored = new Map<string, string>();

const names = () => browser.shown.map((item) => item.file_name);
const selected = () => browser.selectedItems.map((item) => item.file_name);
const at = (name: string) => names().indexOf(name);
const sent = (command: string) =>
  backend.calls.filter((call) => call.command === command).map(({ args }) => args);

/// Every way of changing what is on screen, with the result still on screen.
const REARRANGE: [string, () => void][] = [
  ["sorting by name", () => browser.setSort("name")],
  ["sorting by size", () => browser.setSort("size")],
  ["reversing the order", () => browser.setSort("size", true)],
  ["searching", () => (browser.query = "img")],
  ["hiding videos", () => (browser.kind = "photos")],
  ["hiding what is done", () => (browser.status = "pending")],
];

beforeEach(async () => {
  vi.stubGlobal("navigator", { platform: "Win32", language: "en" });
  vi.stubGlobal("localStorage", {
    getItem: (key: string) => stored.get(key) ?? null,
    setItem: (key: string, value: string) => stored.set(key, value),
  });
  stored.clear();
  backend.calls.length = 0;
  backend.answers = {
    list_queue_items: () => ({ items: FILES, processed: ["/album/other.jpg"] }),
    go_to_file: ({ path }) => ({
      ...buildScreenshotWorkspaceState(),
      item: FILES.find((item) => item.id === path),
    }),
  };
  app = new App();
  app.workspace.data = { ...buildScreenshotWorkspaceState(), item: FILES[1] };
  app.openGrid();
  browser = app.gallery.browser;
  await app.gallery.refresh();
});

describe("filtering and sorting never change which file an action is for", () => {
  it.each(REARRANGE)("reviewing, after %s", async (_, rearrange) => {
    browser.goTo(at("IMG_10.jpg"));
    rearrange();
    await app.review(browser.cursorItem);
    expect(sent("go_to_file")).toEqual([{ path: "/album/IMG_10.jpg" }]);
  });

  it.each(REARRANGE)("a selection, after %s", (_, rearrange) => {
    browser.goTo(at("IMG_1.jpg"));
    browser.toggle(at("clip.mp4"));
    rearrange();
    expect(selected()).toEqual(["IMG_1.jpg", "clip.mp4"]);
  });

  it("a file out of sight receives none, and is still there afterwards", async () => {
    browser.goTo(at("clip.mp4"));
    browser.kind = "photos";
    expect(browser.cursorItem).toBeNull();
    await app.review(browser.cursorItem);
    app.editFromGrid(browser.cursorItem);
    expect(sent("go_to_file")).toEqual([]);
    expect(app.editing).toBeNull();
    expect(browser.selectedOutOfSight).toBe(1);

    browser.kind = "all";
    app.editFromGrid(browser.cursorItem);
    expect(app.editing).toMatchObject({ path: "/album/clip.mp4" });
  });

  it("not even when the files arrive in another order", async () => {
    browser.goTo(at("IMG_10.jpg"));
    backend.answers.list_queue_items = () => ({ items: FILES.toReversed(), processed: [] });
    await app.gallery.refresh();
    await app.review(browser.cursorItem);
    expect(sent("go_to_file")).toEqual([{ path: "/album/IMG_10.jpg" }]);
  });
});

describe("the place in the folder", () => {
  it("is the file under review on the way in, and stays on the way back", () => {
    expect(app.view).toBe("grid");
    expect(browser.cursorItem?.file_name).toBe("IMG_2.jpg");
    browser.goTo(4);
    app.closeGrid();
    expect(app.view).toBe("workspace");
    expect(sent("go_to_file")).toEqual([]);

    // Nothing moved meanwhile: the grid is as it was left.
    app.openGrid();
    expect(browser.cursor).toBe(browser.shown[4].id);
  });

  it("follows the review once it moves", () => {
    app.closeGrid();
    app.workspace.data = { ...app.workspace.data, item: FILES[4] };
    app.openGrid();
    expect(browser.cursorItem?.file_name).toBe("other.jpg");
  });

  it("keeps the name being typed only for the same file", async () => {
    app.workspace.renameValue = "beach";
    await app.review(FILES[1]);
    expect(app.workspace.renameValue).toBe("beach");
    await app.review(FILES[2]);
    expect(app.workspace.renameValue).toBe("");
  });

  it("keeps what was marked to trim, only for the same video", () => {
    app.closeGrid();
    const { workspace } = app;
    const marks = { start: 2, end: 9 };
    const leaveVideo = () => {
      workspace.data = { ...workspace.data, item: FILES[3] };
      workspace.video = { currentTime: 4 } as HTMLVideoElement;
      workspace.trimPanel = { getTrimRange: () => marks } as unknown as typeof workspace.trimPanel;
      app.openGrid();
    };
    leaveVideo();
    expect(workspace.takeResumeTime("/album/clip.mp4")).toBe(4);
    expect(workspace.takeResumeTrim("/album/clip.mp4")).toMatchObject(marks);
    expect(workspace.takeResumeTrim("/album/clip.mp4")).toBeNull();

    app.closeGrid();
    leaveVideo();
    expect(workspace.takeResumeTrim("/album/another.mp4")).toBeNull();
  });

  it("stays in the grid when the file is gone, with a list that is right", async () => {
    backend.answers.go_to_file = () => Promise.reject("action.fileGone");
    backend.answers.list_queue_items = () => ({ items: FILES.slice(1), processed: [] });
    await app.review(FILES[0]);
    await Promise.resolve();
    expect(app.view).toBe("grid");
    expect(app.notices.message).toBe("action.fileGone");
    expect(names()).not.toContain("IMG_1.jpg");
  });
});

describe("selecting", () => {
  beforeEach(() => browser.setSort("name"));

  it("ticks a whole day, and takes it out when it is already in", () => {
    browser.setSort("captured");
    const later = { ...file("later.jpg", 5), exif_date: "2024-08-13 10:00:00" };
    browser.show([...FILES, later]);
    browser.goTo(at("later.jpg"));
    const [first, second] = browser.sections.map((_, section) => section);

    browser.toggleSection(first);
    expect(selected()).toHaveLength(6);
    browser.toggleSection(second);
    expect(browser.isSectionSelected(second)).toBe(false);
    expect(browser.isSectionSelected(first)).toBe(true);
    // One missing: the first press completes it.
    browser.toggle(0);
    browser.toggleSection(first);
    expect(selected()).toHaveLength(5);
  });

  it("takes a range in the order on screen", () => {
    expect(names()).toEqual(["clip.mp4", "IMG_1.jpg", "IMG_2.jpg", "IMG_10.jpg", "other.jpg"]);
    browser.goTo(1);
    browser.goTo(3, { extend: true });
    expect(selected()).toEqual(["IMG_1.jpg", "IMG_2.jpg", "IMG_10.jpg"]);
    // The range turns around the file where it started.
    browser.goTo(0, { extend: true });
    expect(selected()).toEqual(["IMG_1.jpg", "clip.mp4"]);
  });

  it("starts the range at the cursor, chosen or not", () => {
    browser.goTo(3, { extend: true });
    expect(selected()).toEqual(["IMG_2.jpg", "IMG_10.jpg"]);
  });

  it("moves the cursor without selecting when asked to", () => {
    browser.goTo(1);
    browser.goTo(4, { keep: true });
    expect(selected()).toEqual(["IMG_1.jpg"]);
    browser.toggle(4);
    expect(selected()).toEqual(["IMG_1.jpg", "other.jpg"]);
  });

  it("turns a whole range on or off", () => {
    browser.toggle(1);
    browser.toggleRange(3);
    expect(selected()).toHaveLength(3);
    browser.toggleRange(2);
    expect(selected()).toEqual(["IMG_1.jpg"]);
  });

  it("adds a box to what there was", () => {
    browser.selectBox([1, 2], new Set(["/album/other.jpg"]));
    expect(selected()).toEqual(["IMG_1.jpg", "IMG_2.jpg", "other.jpg"]);
    browser.selectBox([], new Set());
    expect(selected()).toEqual([]);
  });

  it("selects everything in sight without letting go of the rest", () => {
    browser.toggle(at("clip.mp4"));
    browser.query = "img";
    browser.selectShown();
    expect(selected()).toHaveLength(4);
    expect(browser.selectedOutOfSight).toBe(1);
  });

  it("forgets files that are gone", async () => {
    browser.selectShown();
    backend.answers.list_queue_items = () => ({ items: FILES.slice(0, 2), processed: [] });
    await app.gallery.refresh();
    expect(selected()).toEqual(["IMG_1.jpg", "IMG_2.jpg"]);
  });
});

it("remembers the order and the size, but not the filters", () => {
  browser.setSort("size", true);
  browser.tileSize = 220;
  browser.saveView();
  browser.query = "img";
  const next = new App().gallery.browser;
  expect(next).toMatchObject({ sort: "size", descending: true, tileSize: 220, query: "" });
});
