import { beforeEach, describe, expect, it, vi } from "vitest";

const backend = vi.hoisted(() => ({
  calls: [] as { command: string; args: unknown }[],
  answers: {} as Record<string, unknown>,
}));

vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {} }));
vi.mock("../errorReporter", () => ({
  invokeLogged: async (command: string, args?: unknown) => {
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

import { defaultBatchSettings } from "../batch";
import {
  buildScreenshotBatchItems,
  buildScreenshotBatchJob,
  buildScreenshotWorkspaceState,
} from "../screenshotDemo";
import { App } from "./app.svelte";

let app: App;
const items = buildScreenshotBatchItems().map((item) => ({ ...item, paths: [`D:/album/${item.file_name}`] }));
const started = () => backend.calls.filter(({ command }) => command === "start_batch_job");

beforeEach(() => {
  vi.stubGlobal("navigator", { platform: "Win32", language: "en" });
  vi.stubGlobal("document", { activeElement: null, body: {} });
  vi.stubGlobal("window", { __TAURI_INTERNALS__: {}, location: { search: "" } });
  backend.calls.length = 0;
  backend.answers = {
    get_batch_presets: [],
    get_last_batch_settings: null,
    start_batch_job: buildScreenshotBatchJob(false),
  };
  app = new App();
  app.preferences.showWelcome = false;
  app.workspace.data = buildScreenshotWorkspaceState();
  app.batch.capabilities = { ...app.batch.capabilities, heic_decode: true };
  app.batch.use(items);
});

describe("choosing files to convert", () => {
  it("starts with every file, and can keep only one kind", () => {
    expect(app.batch.selectedItems).toHaveLength(items.length);
    app.batch.selectOnly((item) => item.is_video);
    expect(app.batch.selectedItems.every((item) => item.is_video)).toBe(true);
    expect(app.batch.bytes).toBe(
      items.filter((item) => item.is_video).reduce((sum, item) => sum + item.size_bytes, 0),
    );
  });

  it("adds a job and stays there, ready for another", async () => {
    app.batch.open = true;
    await app.batch.start();
    expect(started()).toHaveLength(1);
    expect(app.view).toBe("batch");
    expect(app.jobs.running).toBe(true);
    expect(app.batch.canStart).toBe(false);

    app.batch.browser.selectShown();
    expect(app.batch.canStart).toBe(true);
  });

  it("keeps what was chosen if the job could not be added", async () => {
    backend.answers.start_batch_job = new Error("jobs.queueFull");
    await app.batch.start();
    expect(app.notices.errors).toHaveLength(1);
    expect(app.batch.canStart).toBe(true);
  });

  it("asks again before replacing the originals of other files", async () => {
    backend.answers.get_backup_folders = ["D:/album/_originals"];
    await app.batch.askToReplace();
    await app.batch.confirmReplacing();
    await app.batch.start();
    expect(started()[0].args).toMatchObject({
      settings: { output: { mode: "replace_original", backup: true, confirmed: true } },
    });
    expect(app.batch.replaces).toBe(false);
  });

  describe("with permission to replace the originals of some files", () => {
    const folders = ["D:/album/.quick-media-organizer/backups"];
    const paths = () => started().map(({ args }) => (args as { paths: string[] }).paths);

    beforeEach(async () => {
      backend.answers.get_backup_folders = folders;
      app.batch.use(items.slice(0, 2));
      await app.batch.askToReplace();
      await app.batch.confirmReplacing();
      expect(app.batch.replaces).toBe(true);
      expect(started()).toEqual([]);
    });

    it("asks again if there is another one when it starts, with the new count", async () => {
      backend.answers.get_backup_folders = [...folders, "D:/other/.quick-media-organizer/backups"];
      app.batch.browser.show(items);
      app.batch.browser.selectShown();
      await app.batch.start();
      expect(started()).toEqual([]);
      expect(app.batch.replacing).toMatchObject({
        count: items.length,
        folders: backend.answers.get_backup_folders,
      });

      // It is the answer to "Replace 12", so nothing else has to be pressed.
      await app.batch.confirmReplacing();
      expect(paths()).toEqual([items.flatMap((item) => item.paths)]);
    });

    it("asks again for a selection that comes from the grid", async () => {
      backend.answers.get_ffmpeg_capabilities = app.batch.capabilities;
      await app.batch.show([items[2]]);
      await app.batch.start();
      expect(started()).toEqual([]);
      expect(app.batch.replacing?.count).toBe(1);

      app.batch.keepOriginals();
      expect(app.batch.replaces).toBe(false);
      expect(started()).toEqual([]);
    });

    it("asks again if there is no longer a folder to undo it in", async () => {
      expect(app.workspace.data.folder_path).toBeTruthy();
      app.workspace.data = { ...app.workspace.data, folder_path: null };
      await app.batch.start();
      expect(started()).toEqual([]);
      expect(app.batch.replacing?.undoIn).toBeNull();
    });

    it("does not ask again for fewer files", async () => {
      app.batch.browser.selected = new Set([items[0].id]);
      await app.batch.start();
      expect(app.batch.replacing).toBeNull();
      expect(paths()).toEqual([items[0].paths]);
    });

    it("does not start if it cannot tell where the originals would go", async () => {
      backend.answers.get_backup_folders = new Error("os error 5");
      app.batch.use(items);
      await app.batch.start();
      expect(started()).toEqual([]);
      expect(app.notices.errors).toHaveLength(1);
    });
  });

  it("forgets the estimate once something else is chosen", () => {
    app.batch.showEstimate({
      bytes_before: 10,
      estimated_bytes_after: 5,
      sampled_files: 1,
      total_files: 1,
      failed_samples: 0,
    });
    expect(app.batch.estimate).not.toBeNull();
    app.batch.settings.image.quality -= 1;
    expect(app.batch.estimate).toBeNull();
  });
});

describe("optimizing the file on screen", () => {
  it("adds it without leaving the review", async () => {
    backend.answers.get_ffmpeg_capabilities = app.batch.capabilities;
    await app.batch.optimizeNow(items[0]);
    expect(started()[0].args).toEqual({ paths: items[0].paths, settings: defaultBatchSettings() });
    expect(app.view).toBe("workspace");
  });
});
