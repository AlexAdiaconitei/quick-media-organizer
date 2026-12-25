import { beforeEach, describe, expect, it } from "vitest";

import { ClipEditor } from "./clipEditor.svelte";
import { TimelineEditor, type FramePlayer } from "./editor.svelte";

class FakePlayer implements FramePlayer {
  shown: number[] = [];
  rate = 0;
  show(ms: number) {
    this.shown.push(ms);
  }
  play(rate: number) {
    this.rate = rate;
  }
  pause() {
    this.rate = 0;
  }
}

let timeline: TimelineEditor;
let clips: ClipEditor;
let player: FakePlayer;
const times = () => clips.list.map(({ startMs, endMs }) => [startMs, endMs]);
const names = () => clips.list.map((clip) => clips.nameOf(clip));

function mark(startMs: number, endMs: number) {
  timeline.seek(startMs);
  timeline.markIn();
  timeline.seek(endMs);
  timeline.markOut();
}

beforeEach(() => {
  timeline = new TimelineEditor({ durationMs: 60_000, fps: 25 });
  timeline.resize(600);
  player = new FakePlayer();
  timeline.connect(player);
  clips = new ClipEditor(timeline, {
    video: "match",
    clips: [
      { startMs: 30_000, endMs: 40_000 },
      { startMs: 5000, endMs: 35_000, name: "goal" },
    ],
  });
});

describe("making clips", () => {
  it("takes what is marked, also over another clip, and selects it", () => {
    expect(clips.canAdd).toBe(false);
    mark(32_000, 38_000);
    clips.add();
    expect(times().at(-1)).toEqual([32_000, 38_000]);
    expect(clips.selected?.startMs).toBe(32_000);
    expect(timeline.hasMarks).toBe(false);
    clips.undo();
    expect(times()).toHaveLength(2);
    // The parts of the other mode have their own history.
    expect(timeline.canUndo).toBe(false);
    expect(timeline.untouched).toBe(true);
  });

  it("draws one by dragging, in either direction", () => {
    clips.beginDraw(20_000);
    clips.dragTo(12_000, false);
    expect(times().at(-1)).toEqual([12_000, 20_000]);
    expect(player.shown.at(-1)).toBe(12_000);
    clips.dragTo(26_000, false);
    clips.endDrag();
    expect(times().at(-1)).toEqual([20_000, 26_000]);
    expect(clips.dragging).toBeNull();
    clips.undo();
    expect(times()).toHaveLength(2);
  });

  it("draws nothing with a click or when it is cancelled", () => {
    clips.beginDraw(20_000);
    clips.endDrag();
    expect(timeline.playheadMs).toBe(20_000);
    clips.beginDraw(20_000);
    clips.dragTo(26_000, false);
    clips.cancelDrag();
    expect(times()).toHaveLength(2);
    expect(clips.canUndo).toBe(false);
  });
});

describe("the names on the list", () => {
  it("follow the order, except those that were written", () => {
    expect(names()).toEqual(["match_01", "goal"]);
    clips.move(2, 0);
    expect(names()).toEqual(["goal", "match_02"]);
    clips.setTemplate("{n} {video}");
    expect(names()).toEqual(["goal", "02 match"]);
    // Leaving the field without changes does not fix the name.
    clips.rename(1, "02 match");
    clips.move(1, 0);
    expect(names()).toEqual(["01 match", "goal"]);
    clips.rename(2, "");
    expect(names()).toEqual(["01 match", "02 match"]);
  });
});

describe("changing the order", () => {
  it("is undone in one step for each drag", () => {
    clips.duplicate(1);
    clips.move(2, 1);
    clips.move(2, 0);
    clips.finishMove();
    expect(clips.list[0].id).toBe(2);
    clips.undo();
    expect(clips.list.map(({ id }) => id)).toEqual([1, 3, 2]);
  });
});

describe("the edges of a clip", () => {
  it("go over other clips, by dragging and by frames", () => {
    clips.beginDrag(1, "start");
    clips.dragTo(7000, false);
    clips.endDrag();
    expect(times()[0]).toEqual([7000, 40_000]);
    clips.nudgeEdge(1, "end", 2);
    clips.nudgeEdge(1, "end", 1);
    clips.finishNudge();
    expect(times()[0]).toEqual([7000, 40_120]);
    clips.undo();
    expect(times()[0]).toEqual([7000, 40_000]);
  });
});

describe("playing", () => {
  it("stops at the end of the clip", () => {
    clips.play(1);
    expect(player.shown.at(-1)).toBe(30_000);
    expect(clips.playing?.id).toBe(1);
    timeline.playedTo(39_900);
    expect(player.rate).toBe(1);
    timeline.playedTo(39_990);
    expect(player.rate).toBe(0);
    expect(clips.playing).toBeNull();
  });

  it("goes through all of them as listed, also backwards in time", () => {
    clips.playAll();
    timeline.playedTo(39_990);
    expect(clips.playing?.id).toBe(2);
    expect(player.shown.at(-1)).toBe(5000);
    expect(player.rate).toBe(1);
    // Over the first one again, without leaving the second.
    timeline.playedTo(33_000);
    expect(clips.playing?.id).toBe(2);
    timeline.playedTo(34_990);
    expect(player.rate).toBe(0);
  });

  it("goes on after a clip that reaches the end of the video", () => {
    clips.setEdge(1, "end", 60_000);
    clips.playAll();
    timeline.playedTo(59_962);
    expect(clips.playing?.id).toBe(2);
    timeline.pause();
    expect(clips.playing).toBeNull();
  });
});
