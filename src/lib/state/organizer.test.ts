import { beforeEach, describe, expect, it, vi } from "vitest";

const backend = vi.hoisted(() => ({
  calls: [] as { command: string; args: Record<string, any> }[],
  answers: {} as Record<string, (args: Record<string, any>) => unknown>,
}));

vi.mock("../errorReporter", () => ({
  invokeLogged: async (command: string, args: Record<string, any> = {}) => {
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
import type { BlockRequest, MediaItem } from "../types";
import { App } from "./app.svelte";

const file = (file_name: string): MediaItem => ({
  id: `/album/${file_name}`,
  paths: [`/album/${file_name}`],
  file_name,
  extension: "jpg",
  size_bytes: 1,
  is_video: false,
  kind: "single",
});
const names = ["a.jpg", "b.jpg", "c.jpg", "d.jpg"];
const ids = names.map((name) => `/album/${name}`);

let app: App;
let busy: string[];

const runs = () => backend.calls.filter(({ command }) => command === "run_block");
const select = (...files: string[]) => {
  const { browser } = app.gallery;
  browser.selected = new Set(files.map((name) => `/album/${name}`));
  browser.cursor = `/album/${files[0]}`;
};

beforeEach(() => {
  vi.stubGlobal("navigator", { platform: "Win32", language: "en" });
  vi.stubGlobal("document", { querySelector: () => null, activeElement: null });
  backend.calls.length = 0;
  busy = [];
  app = new App();
  app.workspace.data = buildScreenshotWorkspaceState();
  app.workspace.gridOpen = true;
  app.gallery.browser.sort = "name";
  app.gallery.browser.show(names.map(file));
  backend.answers = {
    preview_block: ({ request }) => {
      const { files, action } = request as BlockRequest;
      return {
        count: files.length,
        names: files.map((id, index) => ({
          id,
          from: id.slice(7),
          to: `n_${index}.jpg`,
          to_id: action.kind === "rename" ? `/album/n_${index}.jpg` : `/other/${id}`,
        })),
        sidecars: 0,
        renamed: 0,
        unchanged: 0,
        in_use: files.filter((id) => busy.includes(id)).map((id) => ({ id, name: id.slice(7) })),
        signature: files.join(),
      };
    },
    run_block: () => ({
      success: true,
      message_key: "bulk.moved",
      message_args: {},
      notes: [],
      undo_history_trimmed: false,
      state: app.workspace.data,
    }),
  };
});

describe("many files at once", () => {
  it("moves what is selected and leaves the keyboard on the next file", async () => {
    select("b.jpg", "c.jpg");
    await app.organizer.moveTo("trips");
    expect(runs()).toHaveLength(1);
    expect(runs()[0].args).toEqual({
      request: { files: [ids[1], ids[2]], action: { kind: "move", folder: "trips" } },
      signature: [ids[1], ids[2]].join(),
    });
    expect(app.gallery.browser.cursor).toBe(ids[3]);
    expect(app.gallery.browser.selected.size).toBe(0);
  });

  it("acts on the file with the cursor when nothing is selected, and on nothing without one", async () => {
    app.gallery.browser.cursor = ids[0];
    await app.organizer.trash();
    expect(runs()[0].args.request.files).toEqual([ids[0]]);
    app.gallery.browser.cursor = null;
    await app.organizer.trash();
    expect(runs()).toHaveLength(1);
  });

  it("asks how many before deleting several, and Enter alone does not accept it", async () => {
    select("a.jpg", "b.jpg");
    await app.organizer.trash();
    expect(runs()).toEqual([]);
    expect(app.notices.confirm).toMatchObject({
      message: "Move 2 files to _deleted?",
      confirmLabel: "Delete 2",
      careful: true,
    });
    app.notices.confirm?.onConfirm();
    await vi.waitFor(() => expect(runs()).toHaveLength(1));
  });

  it("says how many of them the filters hide before moving", async () => {
    select("a.jpg", "b.jpg", "c.jpg");
    app.gallery.browser.query = "a.jpg";
    await app.organizer.moveTo("trips");
    expect(runs()).toEqual([]);
    expect(app.notices.confirm?.message).toBe(
      'Move 3 files to "trips"? 2 of the selected files are hidden by the filters.',
    );
  });

  it("names the files that a job uses, and goes on without them if the user agrees", async () => {
    busy = [ids[1]];
    select("a.jpg", "b.jpg");
    await app.organizer.moveTo("trips");
    expect(app.notices.confirm?.message).toContain("b.jpg");
    app.notices.confirm?.onConfirm();
    await vi.waitFor(() => expect(runs()).toHaveLength(1));
    expect(runs()[0].args).toMatchObject({ request: { files: [ids[0]] }, signature: ids[0] });

    select("b.jpg");
    await app.organizer.moveTo("trips");
    expect(app.notices.message).toContain("A job is using those files");
    expect(runs()).toHaveLength(1);
  });

  it("shows the names before renaming, and keeps the same files selected", async () => {
    vi.useFakeTimers();
    select("c.jpg", "a.jpg");
    app.organizer.openRename();
    const { rename } = app.organizer;
    rename!.base = "n";
    rename!.refresh();
    expect(rename!.plan).toBeNull();
    await vi.advanceTimersByTimeAsync(500);
    vi.useRealTimers();
    // In the order that they have on the screen.
    expect(rename!.plan?.preview.names.map(({ from }) => from)).toEqual(["a.jpg", "c.jpg"]);
    expect(runs()).toEqual([]);
    await app.organizer.applyRename();
    expect(runs()[0].args.request.action).toEqual({ kind: "rename", base: "n", start: 1 });
    expect([...app.gallery.browser.selected].sort()).toEqual(["/album/n_0.jpg", "/album/n_1.jpg"]);
  });

  it("keeps a name half typed for the file under review", async () => {
    app.workspace.renameValue = "half";
    select("a.jpg");
    await app.organizer.moveTo("trips");
    expect(app.workspace.renameValue).toBe("half");
  });

  it("does not move the file under review while a name is waiting for it", async () => {
    app.workspace.gridOpen = false;
    app.workspace.data.favorite_folders = ["trips"];
    app.workspace.renameValue = "half";
    app.moveToFavorite(1);
    await vi.waitFor(() => expect(app.notices.message).toContain("typed a name"));
    app.workspace.renameValue = "";
    app.moveToFavorite(1);
    await vi.waitFor(() => expect(runs()).toHaveLength(1));
    app.moveToFavorite(2);
    expect(app.notices.message).toContain("number 2");
  });
});

describe("the progress of the files that move", () => {
  it("is shown after a moment even if the first file takes minutes, and goes at the end", async () => {
    vi.useFakeTimers();
    let finish = (_: unknown) => {};
    const answer = backend.answers.run_block({});
    backend.answers.run_block = () => new Promise((resolve) => (finish = resolve));
    select("a.jpg");
    const moving = app.organizer.moveTo("trips");
    await vi.advanceTimersByTimeAsync(1);
    app.workspace.followBlock({ done: 0, total: 1, part: 0 });
    expect(app.workspace.blockShown).toBe(false);
    await vi.advanceTimersByTimeAsync(1000);
    expect(app.workspace.blockShown).toBe(true);
    finish(answer);
    await moving;
    vi.useRealTimers();
    expect(app.workspace.blockShown).toBe(false);
    // One that arrives late does not bring it back.
    app.workspace.followBlock({ done: 1, total: 1, part: 0 });
    expect(app.workspace.block).toBeNull();
  });
});
