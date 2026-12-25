import { beforeEach, describe, expect, it, vi } from "vitest";

const backend = vi.hoisted(() => ({
  calls: [] as { command: string; args?: Record<string, unknown> }[],
  answers: {} as Record<string, unknown>,
}));

vi.mock("../errorReporter", () => ({
  invokeLogged: async (command: string, args?: Record<string, unknown>) => {
    backend.calls.push({ command, args });
    const answer = backend.answers[command];
    if (answer instanceof Error) throw answer.message;
    return answer;
  },
  reportError: async () => {},
  getErrorLog: async () => [],
  getErrorLogPath: async () => "",
  initErrorReporting: () => {},
}));

vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {} }));

import { buildScreenshotStorage, buildScreenshotWorkspaceState } from "../screenshotDemo";
import { App } from "./app.svelte";

let app: App;
const commands = () => backend.calls.map(({ command }) => command);
const settle = () => new Promise((done) => setTimeout(done));

beforeEach(() => {
  vi.stubGlobal("navigator", { platform: "Win32", language: "en" });
  backend.calls.length = 0;
  backend.answers = {
    get_storage_overview: buildScreenshotStorage(true),
    delete_orphan_backups: { count: 2, bytes: 1024, kept: 1 },
    recover_originals: 1,
    get_state: { ...buildScreenshotWorkspaceState(), total: 99, sort_mode: "exif_date" },
  };
  app = new App();
  app.workspace.data = buildScreenshotWorkspaceState();
});

describe("the storage section", () => {
  it("measures only when it is opened", async () => {
    app.openOptions();
    expect(commands()).toEqual([]);
    await app.storedFiles.toggle();
    expect(commands()).toEqual(["get_storage_overview"]);
  });

  it("deletes the listed backups only after the user agrees", async () => {
    await app.storedFiles.toggle();
    const album = app.storedFiles.overview!.albums[0];
    app.storedFiles.askToDelete(album);
    expect(app.notices.confirm?.message).toContain("5.7 GB");
    expect(app.notices.confirm?.confirmLabel).toBe("Delete backups");
    expect(app.notices.confirm?.irreversible).toBe(true);
    expect(commands()).not.toContain("delete_orphan_backups");

    app.notices.confirm?.onConfirm();
    await settle();
    expect(app.notices.confirm).toBeNull();
    const call = backend.calls.find(({ command }) => command === "delete_orphan_backups");
    expect(call?.args).toEqual({ paths: album.orphans.map(({ path }) => path) });
    expect(app.notices.message).toContain("1 were kept");
    expect(commands().at(-1)).toBe("get_storage_overview");
  });

  it("shows what was recovered without losing the options being edited", async () => {
    await app.storedFiles.toggle();
    app.workspace.data.sort_mode = "file_name";
    await app.storedFiles.recover(app.storedFiles.overview!.albums[0]);
    expect(app.workspace.data.total).toBe(99);
    expect(app.workspace.data.sort_mode).toBe("file_name");
  });

  it("explains a history that cannot be read", async () => {
    backend.answers.get_storage_overview = new Error("storage.unreadable");
    await app.storedFiles.toggle();
    expect(app.storedFiles.failed).toBe(true);
    expect(app.notices.message).toContain("could not be read");
  });
});
