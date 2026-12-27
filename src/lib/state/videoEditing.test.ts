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

import type { CutRequest, VideoEdit } from "../types";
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
  mode: "parts",
  clips: [],
  clip_names: null,
};

const WITH_CLIPS: VideoEdit = {
  ...CUTS,
  mode: "clips",
  clips: [
    { start_ms: 30_000, end_ms: 40_000, name: "goal" },
    { start_ms: 5000, end_ms: 35_000, name: null },
    { start_ms: 12_000, end_ms: 15_000, name: "taken" },
  ],
  clip_names: "{n} {video}",
};

/// With three clips and a job that says how each of them ended.
async function exportClips(states: string[], entry: Partial<VideoEdit> = {}) {
  backend.answers.open_video_edit = () => ({
    version: "v1",
    edit: { ...WITH_CLIPS, ...entry },
    changed: false,
  });
  backend.answers.start_cut_job = () => ({ job_id: "a", kind: "cut", running: true, items: [] });
  const jobs = new Jobs();
  const editing = await open({}, jobs);
  await editing.export.start();
  const items = states.map((state, index) => ({ id: `${index}`, state, notes: [] }));
  await jobs.applyDone({ job_id: "a", kind: "cut", running: false, finalized: true, items } as never);
  return { editing, jobs };
}

const requests = () =>
  backend.calls
    .filter(({ command }) => command === "start_cut_job")
    .map(({ args }) => args.request as CutRequest);

async function open(entry: EditorEntry = {}, jobs = new Jobs()) {
  const editing = new VideoEditing("D:\\match.mp4", entry, jobs, () => {});
  await settle();
  return editing;
}

beforeEach(() => {
  vi.stubGlobal("document", { createElement: () => ({ canPlayType: () => "" }) });
  backend.calls = [];
  backend.answers = {
    probe_media: () => ({ duration_ms: 60_000, fps: 25, video_codec: "h264", size_bytes: 6000 }),
    open_video_edit: () => ({ version: "v1", edit: null, changed: false }),
    check_cut_names: ({ names }) =>
      (names as string[]).map((name) => ({
        wanted: name,
        name: name === "taken" ? "taken (2)" : name,
        file: `${name}.mp4`,
        problem: name === "taken" ? "taken" : null,
      })),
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
      drop_audio: false,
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

  it("can go without its sound, also when nothing else is removed", async () => {
    const probe = { duration_ms: 60_000, fps: 25, video_codec: "h264", size_bytes: 6000 };
    backend.answers.probe_media = () => ({ ...probe, audio_codec: "aac", audio_bit_rate: 400 });
    const editing = await open();
    expect([editing.hasCuts, editing.canExport, editing.finalBytes]).toEqual([false, true, 6000]);
    editing.export.setWithoutSound(true);
    // 400 bits a second are 3000 bytes a minute.
    expect(editing.finalBytes).toBe(3000);
    expect(editing.export.request()).toMatchObject({
      keep: [{ start_ms: 0, end_ms: 60_000 }],
      drop_audio: true,
    });
    editing.export.setExact(true);
    expect(editing.export.request().precision).toMatchObject({ mode: "exact", video: { audio: "drop" } });

    backend.answers.probe_media = () => ({ ...probe, audio_codec: "aac", audio_bit_rate: null });
    const unknown = await open();
    unknown.export.setWithoutSound(true);
    expect(unknown.finalBytes).toBeNull();

    backend.answers.probe_media = () => ({ ...probe, audio_codec: null, audio_bit_rate: null });
    const silent = await open();
    silent.export.setWithoutSound(true);
    expect([silent.canExport, silent.export.dropsAudio]).toEqual([false, false]);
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

describe("clips", () => {
  const times = (editing: VideoEditing) =>
    editing.clips?.list.map(({ startMs, endMs }) => [startMs, endMs]);

  it("are saved next to the cuts, and neither mode touches the work of the other", async () => {
    const editing = await open({ keep: { startMs: 12_000, endMs: 60_000 } });
    editing.setMode("clips");
    editing.timeline?.seek(30_000);
    editing.timeline?.markIn();
    editing.timeline?.seek(40_000);
    editing.timeline?.markOut();
    editing.clips?.add();
    editing.follow();
    await settle();
    expect(lastSaved()).toMatchObject({
      mode: "clips",
      keep: [{ start_ms: 12_000, end_ms: 60_000 }],
      clips: [{ start_ms: 30_000, end_ms: 40_000, name: null }],
      clip_names: null,
    });

    editing.setMode("parts");
    editing.startOver();
    editing.follow();
    await settle();
    expect(lastSaved()).toMatchObject({ mode: "parts", clips: [{ start_ms: 30_000 }] });
    expect(parts(editing)).toEqual([[0, 60_000]]);

    editing.setMode("clips");
    editing.startOver();
    editing.follow();
    await settle();
    expect(lastSaved()).toBeNull();
  });

  it("come back in the order they had, overlapping and with their names", async () => {
    backend.answers.open_video_edit = () => ({ version: "v1", edit: WITH_CLIPS, changed: false });
    const editing = await open();
    expect(editing.mode).toBe("clips");
    expect(times(editing)).toEqual([[30_000, 40_000], [5000, 35_000], [12_000, 15_000]]);
    expect(editing.clips?.list.map((clip) => editing.clips?.nameOf(clip))).toEqual([
      "goal",
      "02 match",
      "taken",
    ]);
    expect(parts(editing)).toEqual([[12_000, 60_000]]);
  });

  it("are asked about, without the cuts, when the cuts replaced the video", async () => {
    const edit = { ...WITH_CLIPS, mode: "parts", exported: true };
    backend.answers.open_video_edit = () => ({ version: "v2", edit, changed: true });
    const editing = await open({ replaced: true });
    expect(editing.notice).toBe("clipsMoved");
    expect(parts(editing)).toEqual([[0, 60_000]]);
    expect(editing.clips?.list).toHaveLength(3);
    // Without an answer, it has to be asked again.
    expect(await editing.leave()).toBe(true);
    expect(saves()).toEqual([]);
    editing.dismissNotice();
    await settle();
    expect(lastSaved()).toMatchObject({ exported: false, clips: WITH_CLIPS.clips });
  });

  it("do not keep the cuts of a video being replaced from being used up", async () => {
    const edit = { ...WITH_CLIPS, exported: true };
    backend.answers.open_video_edit = () => ({ version: "v1", edit, changed: false });
    const editing = await open();
    editing.follow();
    editing.clips?.remove(1);
    editing.follow();
    await settle();
    expect(lastSaved()?.clips).toHaveLength(2);
    expect(lastSaved()?.exported).toBe(true);
  });

  it("are exported as listed, with the names that are free and never over the video", async () => {
    const { editing } = await exportClips(["done", "done", "done"]);
    expect(requests()).toEqual([
      {
        source: "D:\\match.mp4",
        keep: [
          { start_ms: 30_000, end_ms: 40_000, name: "goal" },
          { start_ms: 5000, end_ms: 35_000, name: "02 match" },
          { start_ms: 12_000, end_ms: 15_000, name: "taken (2)" },
        ],
        any_order: true,
        drop_audio: false,
        output: "separate",
        precision: { mode: "keyframe" },
        destination: { mode: "sibling" },
      },
    ]);
    editing.export.destination = "replace";
    editing.export.show();
    expect(editing.export.destination).toBe("sibling");
  });

  it("can be only the chosen ones, joined in the order of the list", async () => {
    const { editing } = await exportClips(["done", "done", "done"]);
    const { clips, export: exporting } = editing;
    clips?.check(1, true);
    clips?.check(3, true);
    clips?.move(3, 0);
    exporting.show();
    expect(exporting.onlyChecked).toBe(true);
    exporting.joins = true;
    exporting.joinedName = " Best ";
    editing.follow();
    await settle();
    // The keyframe before 12 s is at 10 s.
    expect(editing.finalMs).toBe(5000 + 10_000);
    await exporting.start();
    expect(requests()[1]).toMatchObject({
      keep: [
        { start_ms: 12_000, end_ms: 15_000, name: "Best" },
        { start_ms: 30_000, end_ms: 40_000, name: null },
      ],
      any_order: true,
      output: "joined",
    });
  });

  it("that failed are tried again alone, even after leaving the editor", async () => {
    const { editing, jobs } = await exportClips(["done", "failed", "cancelled"]);
    editing.close();
    jobs.list[0].items[0].source_path = "D:\\match.mp4";
    const back = await open({}, jobs);
    expect(back.export.items).toHaveLength(3);
    expect(back.export.canRetry).toBe(true);
    // The list may be another by now. What failed is still the same.
    back.clips?.startOver();
    back.export.retryExact();
    await settle();
    expect(requests()[1]).toMatchObject({
      keep: [
        { start_ms: 5000, end_ms: 35_000, name: "02 match" },
        { start_ms: 12_000, end_ms: 15_000, name: "taken (2)" },
      ],
      any_order: true,
      output: "separate",
      precision: { mode: "exact" },
    });
  });

  it("are not tried again on a video that changed", async () => {
    const { editing } = await exportClips(["failed", "done", "done"]);
    backend.answers.open_video_edit = () => ({ version: "v2", edit: null, changed: false });
    editing.export.retry();
    await settle();
    expect(requests()).toHaveLength(1);
    expect(editing.notice).toBe("changed");
  });
});
