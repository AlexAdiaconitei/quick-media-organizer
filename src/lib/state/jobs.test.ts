import { beforeEach, describe, expect, it, vi } from "vitest";

const backend = vi.hoisted(() => ({
  calls: [] as string[],
  answers: {} as Record<string, unknown>,
}));

vi.mock("../errorReporter", () => ({
  invokeLogged: async (command: string, args?: { jobId?: string }) => {
    backend.calls.push(args?.jobId ? `${command} ${args.jobId}` : command);
    const answer = backend.answers[command];
    if (answer instanceof Error) throw answer.message;
    return answer;
  },
  reportError: async () => {},
  getErrorLog: async () => [],
  getErrorLogPath: async () => "",
  initErrorReporting: () => {},
}));

import { buildScreenshotBatchJob, buildScreenshotWorkspaceState } from "../screenshotDemo";
import type { BatchJobStatus } from "../types";
import { App } from "./app.svelte";

let app: App;

const job = (job_id: string, over = false): BatchJobStatus => ({
  ...buildScreenshotBatchJob(over),
  job_id,
});

beforeEach(() => {
  vi.stubGlobal("navigator", { platform: "Win32", language: "en" });
  backend.calls.length = 0;
  app = new App();
  app.preferences.showWelcome = false;
  app.workspace.data = buildScreenshotWorkspaceState();
  backend.answers = {
    finalize_batch_job: {
      state: { ...buildScreenshotWorkspaceState(), total: 999 },
      notice: null,
    },
  };
});

describe("the queue of jobs", () => {
  it("updates only the job that an event names", () => {
    app.jobs.list = [job("a"), job("b")];
    const item = { ...job("b").items[4], progress: 0.9 };
    const { items: _, ...summary } = job("b");
    app.jobs.applyItem({ job_id: "b", ...item });
    app.jobs.applyProgress({ ...summary, progress: 0.8 });

    expect(app.jobs.find("a")).toEqual(job("a"));
    expect(app.jobs.find("b")?.items[4].progress).toBe(0.9);
    expect(app.jobs.find("b")?.progress).toBe(0.8);
  });

  it("records a finished job once and shows its files, while the rest go on", async () => {
    app.jobs.list = [job("a"), job("b")];
    app.workspace.renameValue = "half a name";
    await app.jobs.applyDone(job("a", true));
    backend.answers.list_jobs = JSON.parse(JSON.stringify(app.jobs.list));
    await app.jobs.refresh();

    expect(backend.calls).toEqual(["finalize_batch_job a", "list_jobs"]);
    expect(app.workspace.data.total).toBe(999);
    expect(app.workspace.renameValue).toBe("half a name");
    expect(app.jobs.pending.map((one) => one.job_id)).toEqual(["b"]);
  });

  it("keeps a job whose undo could not be saved, and tries again", async () => {
    const recorded = backend.answers.finalize_batch_job;
    backend.answers.finalize_batch_job = new Error("storage.saveFailed");
    await app.jobs.applyDone(job("a", true));
    expect(app.notices.message).toBe("storage.saveFailed");
    expect(app.jobs.find("a")?.finalized).toBe(false);

    backend.answers.finalize_batch_job = recorded;
    app.jobs.openPanel();
    await vi.waitFor(() => expect(app.jobs.find("a")?.finalized).toBe(true));
  });

  it("says where the originals are when a job cannot be undone", async () => {
    backend.answers.finalize_batch_job = {
      state: buildScreenshotWorkspaceState(),
      notice: { key: "storage.batchNotUndoable", args: { path: "D:/backups" } },
    };
    await app.jobs.applyDone(job("a", true));
    expect(app.notices.message).toContain("D:/backups");
  });

  it("finds out about jobs it had not seen", async () => {
    backend.answers.list_jobs = [job("new")];
    app.jobs.applyProgress(job("new"));
    await vi.waitFor(() => expect(app.jobs.running).toBe(true));
  });
});
