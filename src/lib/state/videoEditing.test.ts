import { beforeEach, describe, expect, it, vi } from "vitest";

const backend = vi.hoisted(() => ({
  calls: [] as { command: string; args: Record<string, unknown> }[],
  answers: {} as Record<string, (args: Record<string, unknown>) => unknown>,
}));

vi.mock("../errorReporter", () => ({
  invokeLogged: async (command: string, args: Record<string, unknown> = {}) => {
    backend.calls.push({ command, args });
    return backend.answers[command]?.(args);
  },
  reportError: async () => {},
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {} }));
vi.mock("@tauri-apps/api/core", () => ({ convertFileSrc: (path: string) => path }));

import type { VideoEdit } from "../types";
import { Jobs } from "./jobs.svelte";
import { VideoEditing, type EditorEntry } from "./videoEditing.svelte";

const settle = () => new Promise((done) => setTimeout(done, 1));
const saves = () => backend.calls.filter(({ command }) => command === "save_video_edit");
const lastSaved = () => saves().at(-1)?.args.edit as VideoEdit | null | undefined;
const parts = (editing: VideoEditing) =>
  editing.parts.map(({ startMs, endMs }) => [startMs, endMs]);

const CUTS: VideoEdit = {
  keep: [{ start_ms: 12_000, end_ms: 60_000 }],
  playhead_ms: 20_000,
  exact: false,
  exported: false,
};

async function open(entry: EditorEntry = {}) {
  const editing = new VideoEditing("D:\\match.mp4", entry, new Jobs(), () => {});
  await settle();
  return editing;
}

beforeEach(() => {
  vi.stubGlobal("document", { createElement: () => ({ canPlayType: () => "" }) });
  backend.calls = [];
  backend.answers = {
    probe_media: () => ({ duration_ms: 60_000, fps: 25, video_codec: "h264", size_bytes: 6000 }),
    open_video_edit: () => ({ version: "v1", edit: null, changed: false }),
    keyframe_before: ({ atMs }) => Math.floor(Number(atMs) / 10_000) * 10_000,
    resolve_video_preview: () => ({ mode: "native", playback_path: "" }),
  };
});

describe("cuts that are not exported", () => {
  it("are saved as they are made, for the version of the video that was opened", async () => {
    const editing = await open();
    editing.follow();
    await settle();
    expect(saves()).toEqual([]);

    editing.timeline?.keepOnly({ startMs: 12_000, endMs: 60_000 });
    editing.follow();
    await settle();
    expect(saves()).toHaveLength(1);
    expect(saves()[0].args).toMatchObject({ path: "D:\\match.mp4", version: "v1" });
    expect(lastSaved()?.keep).toEqual([{ start_ms: 12_000, end_ms: 60_000 }]);
    expect(editing.saveState).toBe("saved");
  });

  it("are saved one at a time, and the last ones win", async () => {
    const editing = await open();
    const waiting: (() => void)[] = [];
    backend.answers.save_video_edit = () => new Promise<void>((done) => waiting.push(done));
    for (const endMs of [50_000, 40_000, 30_000]) {
      editing.timeline?.keepOnly({ startMs: 0, endMs });
      editing.follow();
    }
    await settle();
    expect(saves()).toHaveLength(1);
    waiting.shift()?.();
    await settle();
    expect(saves()).toHaveLength(2);
    expect(lastSaved()?.keep).toEqual([{ start_ms: 0, end_ms: 30_000 }]);
    expect(editing.saveState).toBe("saving");
  });

  it("come back with the place where they were left, and the trim of the panel on top", async () => {
    backend.answers.open_video_edit = () => ({ version: "v1", edit: CUTS, changed: false });
    const editing = await open({ atMs: 3000, keep: { startMs: 0, endMs: 50_000 } });
    expect(editing.notice).toBe("recovered");
    expect(editing.timeline?.playheadMs).toBe(20_000);
    expect(parts(editing)).toEqual([[12_000, 50_000]]);
    editing.timeline?.undo();
    expect(parts(editing)).toEqual([[12_000, 60_000]]);
  });

  it("are forgotten once there are none", async () => {
    backend.answers.open_video_edit = () => ({ version: "v1", edit: CUTS, changed: false });
    const editing = await open();
    editing.startOver();
    editing.follow();
    await settle();
    expect(lastSaved()).toBeNull();
  });

  it("keep asking about a video that changed until the user answers", async () => {
    backend.answers.open_video_edit = () => ({ version: "v2", edit: CUTS, changed: true });
    const editing = await open();
    expect(await editing.leave()).toBe(true);
    expect(saves()).toEqual([]);
    editing.dismissNotice();
    await settle();
    expect(saves()[0].args.version).toBe("v2");
  });

  it("are not lost without a word when they cannot be saved", async () => {
    const editing = await open();
    backend.answers.save_video_edit = () => Promise.reject("disk full");
    expect(await editing.leave()).toBe(true);
    editing.timeline?.keepOnly({ startMs: 0, endMs: 30_000 });
    expect(await editing.leave()).toBe(false);
    backend.answers.save_video_edit = () => undefined;
    expect(await editing.leave()).toBe(true);
  });
});

describe("the result", () => {
  it("counts what a fast cut keeps before each part", async () => {
    const editing = await open({ keep: { startMs: 12_000, endMs: 60_000 } });
    editing.follow();
    await settle();
    expect(editing.early).toEqual([{ startMs: 12_000, realMs: 10_000, gapStays: false }]);
    expect(editing.finalMs).toBe(50_000);
    expect(editing.finalBytes).toBe(5000);
    editing.export.setExact(true);
    expect(editing.early).toEqual([]);
    expect(editing.finalMs).toBe(48_000);
  });

  it("is asked for as one file with the pieces that touch joined", async () => {
    const editing = await open({ keep: { startMs: 12_000, endMs: 60_000 } });
    editing.timeline?.seek(30_000);
    editing.timeline?.split();
    editing.export.name = " Final ";
    expect(editing.export.request()).toEqual({
      source: "D:\\match.mp4",
      keep: [{ start_ms: 12_000, end_ms: 60_000, name: "Final" }],
      output: "joined",
      precision: { mode: "keyframe" },
      destination: { mode: "sibling" },
    });
  });

  it("is compressed with an exact cut, and a fast one does not compress", async () => {
    const editing = await open({ keep: { startMs: 12_000, endMs: 60_000 } });
    editing.export.setCompress(true);
    editing.export.setPreset("builtin-max-savings");
    expect(editing.exact).toBe(true);
    expect(editing.export.request().precision).toMatchObject({
      mode: "exact",
      video: { codec: "h265", max_height: 1080 },
    });
    editing.export.setExact(false);
    expect(editing.export.request().precision).toEqual({ mode: "keyframe" });
  });

  /// Those of a video that was replaced do not fit what took its place.
  it("only uses up the cuts when it replaces the video", async () => {
    backend.answers.start_cut_job = () => ({ job_id: "a", running: true, items: [] });
    for (const destination of ["sibling", "replace"] as const) {
      const editing = await open({ keep: { startMs: 12_000, endMs: 60_000 } });
      editing.export.destination = destination;
      await editing.export.start();
      await editing.save();
      expect(lastSaved()?.exported).toBe(destination === "replace");
    }
  });

  it("is not exported from a video that changed meanwhile", async () => {
    const editing = await open({ keep: { startMs: 12_000, endMs: 60_000 } });
    backend.answers.open_video_edit = () => ({ version: "v2", edit: null, changed: false });
    await editing.export.start();
    expect(backend.calls.some(({ command }) => command === "start_cut_job")).toBe(false);
    expect(editing.notice).toBe("changed");
  });
});
