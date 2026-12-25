import { beforeEach, describe, expect, it, vi } from "vitest";

const backend = vi.hoisted(() => ({
  pending: [] as {
    command: string;
    args?: Record<string, unknown>;
    answer: (value: unknown) => void;
    refuse: (error: string) => void;
  }[],
}));

vi.mock("../errorReporter", () => ({
  invokeLogged: (command: string, args?: Record<string, unknown>) =>
    new Promise((answer, refuse) => backend.pending.push({ command, args, answer, refuse })),
  reportError: async () => {},
  getErrorLog: async () => [],
  getErrorLogPath: async () => "",
  initErrorReporting: () => {},
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {} }));
vi.mock("@tauri-apps/api/webview", () => ({
  getCurrentWebview: () => ({ onDragDropEvent: async () => () => {} }),
}));

import { translate } from "../i18n";
import { buildScreenshotBatchJob, buildScreenshotWorkspaceState } from "../screenshotDemo";
import type { AppSettings, WorkspaceInfo } from "../types";
import { App } from "./app.svelte";

let app: App;

const settle = () => new Promise((done) => setTimeout(done));
const folder = (id: string, extra: Partial<WorkspaceInfo> = {}): WorkspaceInfo => ({
  id,
  name: id,
  path: `D:\\${id}`,
  pinned: false,
  availability: "available",
  ...extra,
});
/// Waits for the backend to be asked, and takes that question.
async function asked(command: string) {
  await settle();
  const at = backend.pending.findIndex((call) => call.command === command);
  expect(at, `${command} was not called`).toBeGreaterThanOrEqual(0);
  return backend.pending.splice(at, 1)[0];
}
const stateOf = (id: string) => ({ ...buildScreenshotWorkspaceState(), workspace_id: id });
const closed = () => ({ ...buildScreenshotWorkspaceState(), folder_path: null });

beforeEach(() => {
  vi.stubGlobal("navigator", { platform: "Win32", language: "en" });
  vi.stubGlobal("document", { activeElement: null, querySelector: () => null, getElementById: () => null, documentElement: {} });
  backend.pending.length = 0;
  app = new App();
  app.workspace.data = closed();
  app.home.items = [folder("a"), folder("b"), folder("c")];
});

describe("starting", () => {
  const bootstrap = (workspaces: WorkspaceInfo[], first_run_completed: boolean) => ({
    settings: { locale: "en", first_run_completed, favorite_folders: [] } as AppSettings,
    state: closed(),
    workspaces,
    notices: [],
  });

  it("draws nothing until the backend answers", async () => {
    app.start();
    const call = await asked("get_bootstrap");
    expect(app.started).toBe(false);
    expect(app.preferences.showWelcome).toBe(false);
    call.answer(bootstrap([], true));
    await settle();
    expect(app.started).toBe(true);
    expect(app.view).toBe("home");
  });

  it.each([
    ["no folders, never seen", [], false, true],
    ["no folders, seen", [], true, false],
    ["folders, never seen", [folder("a")], false, false],
  ])("rules with %s", async (_, workspaces, seen, shown) => {
    app.start();
    (await asked("get_bootstrap")).answer(bootstrap(workspaces, seen));
    await settle();
    expect(app.preferences.showWelcome).toBe(shown);
    const saved = backend.pending.some(({ command }) => command === "complete_first_run");
    expect(saved).toBe(shown);
  });

  it("does not start on an error", async () => {
    app.start();
    (await asked("get_bootstrap")).refuse("no");
    await settle();
    expect(app.started).toBe(false);
  });
});

describe("opening", () => {
  it("ends on the last folder chosen, however late the first one answers", async () => {
    void app.home.open(folder("a"));
    const slow = await asked("open_workspace");
    void app.home.open(folder("b"));
    const quick = await asked("open_workspace");
    expect(app.workspace.opening).toEqual({ id: "b" });

    quick.answer(stateOf("b"));
    await settle();
    slow.answer(stateOf("a"));
    await settle();
    expect(app.workspace.data.workspace_id).toBe("b");
    expect(app.workspace.opening).toBeNull();
  });

  it("says nothing about a folder that was given up", async () => {
    void app.home.open(folder("a"));
    const slow = await asked("open_workspace");
    void app.home.cancelOpening();
    (await asked("close_workspace")).answer(closed());
    slow.refuse("storage.unavailable");
    await settle();
    expect(app.notices.confirm).toBeNull();
    expect(app.view).toBe("home");
  });

  it("offers to locate a folder that is not there", async () => {
    void app.home.open(app.home.items[1]);
    (await asked("open_workspace")).refuse("storage.unavailable");
    await settle();
    expect(app.home.items[1].availability).toBe("unavailable");
    expect(app.notices.confirm?.confirmLabel).toBe("Locate folder…");
  });

  it("can go home while another folder is still opening", async () => {
    app.workspace.data = stateOf("a");
    void app.workspace.open("Z:\\asleep");
    const slow = await asked("open_folder");
    void app.goHome();
    (await asked("close_workspace")).answer(closed());
    await settle();
    slow.answer(stateOf("z"));
    await settle();
    expect(app.view).toBe("home");
  });
});

describe("the list", () => {
  it("ignores an answer older than the last question", async () => {
    void app.home.refresh();
    const first = await asked("list_workspaces");
    void app.home.refresh();
    (await asked("list_workspaces")).answer([folder("new")]);
    await settle();
    first.answer([folder("old")]);
    await settle();
    expect(app.home.items.map(({ id }) => id)).toEqual(["new"]);
  });

  it("asks before removing, and again if a history would be lost", async () => {
    app.home.remove(app.home.items[1]);
    expect(backend.pending).toEqual([]);
    expect(app.notices.confirm?.message).toContain("photos and videos are not touched");

    app.notices.confirm?.onConfirm();
    const first = await asked("remove_workspace");
    expect(first.args).toEqual({ id: "b", confirmed: false });
    first.refuse("storage.unusedSession");
    await settle();
    expect(app.notices.confirm?.message).toContain("deletes that history too");
    app.notices.confirm?.onConfirm();
    const second = await asked("remove_workspace");
    expect(second.args).toEqual({ id: "b", confirmed: true });
    second.answer(closed());
    await settle();
    expect(app.home.items.map(({ id }) => id)).toEqual(["a", "c"]);
    expect(app.home.selected?.id).toBe("c");
  });

  it("says why a folder with jobs stays, without offering to go on", async () => {
    app.home.remove(app.home.items[0]);
    app.notices.confirm?.onConfirm();
    (await asked("remove_workspace")).refuse("storage.unfinishedJobs");
    await settle();
    expect(app.notices.confirm).toBeNull();
    expect(translate("en", app.notices.message)).toContain("jobs that are not finished");
    expect(app.home.items.map(({ id }) => id)).toContain("a");

    app.notices.dismiss();
    void app.home.locate(app.home.items[0]);
    (await asked("pick_folder")).answer("D:\\moved");
    (await asked("relocate_workspace")).refuse("storage.unfinishedJobs");
    await settle();
    expect(app.notices.confirm).toBeNull();
    expect(translate("es", app.notices.message)).toContain("trabajos sin terminar");
  });

  it.each(["storage.differentAlbum", "storage.otherSession"])(
    "asks before using a doubtful folder: %s",
    async (question) => {
      void app.home.locate(app.home.items[0]);
      (await asked("pick_folder")).answer("E:\\a");
      const first = await asked("relocate_workspace");
      expect(first.args).toEqual({ id: "a", path: "E:\\a", confirmed: false });
      first.refuse(question);
      await settle();
      app.notices.confirm?.onConfirm();
      expect((await asked("relocate_workspace")).args).toMatchObject({ confirmed: true });
    },
  );

  it("only informs when the folder is already another entry", async () => {
    void app.home.locate(app.home.items[0]);
    (await asked("pick_folder")).answer("D:\\b");
    (await asked("relocate_workspace")).refuse("storage.alreadyRegistered");
    await settle();
    expect(app.notices.confirm).toBeNull();
    expect(app.notices.message).toBe("storage.alreadyRegistered");
  });

  it("explains that a dropped file cannot be added", async () => {
    void app.home.add(["D:\\photo.jpg"], true);
    (await asked("add_workspace")).refuse("storage.unavailable");
    await settle();
    expect(app.notices.message).toBe("Only folders can be added here.");
  });
});

describe("jobs", () => {
  const job = (job_id: string, workspace_id: string, over = false) => ({
    ...buildScreenshotBatchJob(over),
    job_id,
    workspace_id,
    finalized: false,
  });

  it("tells about the one that works before those that wait for a disk", () => {
    const waiting = { ...job("1", "a"), waiting_for: "D:\\a" };
    app.jobs.list = [job("0", "c", true), waiting, job("2", "b")];
    expect(app.home.job()?.job_id).toBe("2");
    expect(app.home.job("a")?.job_id).toBe("1");
    // It is over, and nothing says that it could not be recorded.
    expect(app.home.job("c")).toBeNull();
  });

  it("tells about one that could not be recorded until it is", async () => {
    void app.jobs.applyDone(job("1", "a", true));
    (await asked("finalize_batch_job")).refuse("storage.saveFailed");
    await settle();
    expect(app.home.job("a")?.job_id).toBe("1");

    void app.jobs.recordFinished();
    (await asked("finalize_batch_job")).answer({ state: closed(), notice: null });
    await settle();
    expect(app.home.job("a")).toBeNull();
  });

  it("recording one while a folder opens does not take the user back", async () => {
    void app.workspace.openKnown("a");
    const opening = await asked("open_workspace");
    void app.jobs.applyDone(job("1", "a", true));
    const recording = await asked("finalize_batch_job");
    opening.answer(stateOf("a"));
    await settle();
    recording.answer({ state: closed(), notice: null });
    await settle();
    expect(app.view).toBe("workspace");
    // Opening a folder tries the recording again, which changes nothing.
    (await asked("finalize_batch_job")).answer({ state: stateOf("a"), notice: null });
    (await asked("get_state")).answer(stateOf("a"));
    await settle();
    expect(app.view).toBe("workspace");
  });

  it("a folder that was opening while one was recorded is asked for again", async () => {
    void app.workspace.openKnown("a");
    const opening = await asked("open_workspace");
    void app.jobs.applyDone(job("1", "a", true));
    (await asked("finalize_batch_job")).answer({ state: closed(), notice: null });
    await settle();
    opening.answer(stateOf("a"));
    (await asked("get_state")).answer({ ...stateOf("a"), total: 999 });
    await settle();
    expect(app.workspace.data.total).toBe(999);
  });
});
