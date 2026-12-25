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
const items = buildScreenshotBatchItems();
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
    app.batch.confirmReplacing();
    await app.batch.start();
    expect(started()[0].args).toMatchObject({
      settings: { output: { mode: "replace_original", backup: true, confirmed: true } },
    });
    expect(app.batch.replaces).toBe(false);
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
