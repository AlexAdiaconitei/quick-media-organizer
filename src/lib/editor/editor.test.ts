import { beforeEach, describe, expect, it } from "vitest";

import { TimelineEditor, type FramePlayer } from "./editor.svelte";

const DURATION = 7_200_000;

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

let editor: TimelineEditor;
let player: FakePlayer;
const parts = () => editor.segments.map((s) => [s.startMs, s.endMs]);

function open(ranges?: [number, number][], keyframes: number[] = []) {
  editor = new TimelineEditor({
    durationMs: DURATION,
    fps: 25,
    segments: ranges?.map(([startMs, endMs]) => ({ startMs, endMs })),
    keyframes,
  });
  editor.resize(1_200);
  player = new FakePlayer();
  editor.connect(player);
}

beforeEach(() => open());

describe("a new video", () => {
  it("is kept whole and fits on screen", () => {
    expect(parts()).toEqual([[0, DURATION]]);
    expect(editor.view).toEqual({ startMs: 0, spanMs: DURATION });
    expect(player.shown).toEqual([0]);
  });
});

describe("moving around", () => {
  it("steps by frames and seconds and shows each one", () => {
    editor.seek(3_600_000);
    editor.stepFrames(1);
    expect(editor.playheadMs).toBe(3_600_040);
    editor.stepFrames(-2);
    expect(editor.playheadMs).toBe(3_599_960);
    editor.stepSeconds(1);
    expect(editor.playheadMs).toBe(3_600_960);
    expect(player.shown.at(-1)).toBe(3_600_960);
  });

  it("stays between the first and the last frame", () => {
    editor.seek(-5);
    expect(editor.playheadMs).toBe(0);
    editor.seek(DURATION * 2);
    expect(editor.playheadMs).toBe(DURATION - 40);
  });

  it("brings the playhead back into a zoomed view", () => {
    editor.zoom(0.01);
    editor.seek(5_000_000);
    expect(editor.view.startMs).toBeLessThan(5_000_000);
    expect(editor.view.startMs + editor.view.spanMs).toBeGreaterThan(5_000_000);
  });
});

describe("playback", () => {
  it("speeds up with every press of L and J, and turns around", () => {
    editor.seek(60_000);
    editor.shuttle(1);
    editor.shuttle(1);
    expect(player.rate).toBe(2);
    editor.shuttle(-1);
    expect(player.rate).toBe(-1);
    for (let i = 0; i < 9; i += 1) editor.shuttle(-1);
    expect(player.rate).toBe(-8);
    editor.togglePlay();
    expect(editor.rate).toBe(0);
    expect(player.rate).toBe(0);
  });

  it("follows the video and stops at the end", () => {
    editor.togglePlay();
    editor.playedTo(1_010);
    expect(editor.playheadMs).toBe(1_000);
    editor.playedTo(DURATION);
    expect(editor.rate).toBe(0);
    expect(editor.playheadMs).toBe(DURATION - 40);
  });

  it("starts over when played from the end", () => {
    editor.seek(DURATION);
    editor.togglePlay();
    expect(editor.playheadMs).toBe(0);
  });

  it("stops when the user goes somewhere else", () => {
    editor.togglePlay();
    editor.stepFrames(1);
    expect(player.rate).toBe(0);
  });
});

describe("marking and removing", () => {
  it("removes the warm-up, the break and what follows the match", () => {
    editor.seek(600_000);
    editor.markOut();
    editor.remove();
    editor.seek(3_300_000);
    editor.markIn();
    editor.seek(4_200_000);
    editor.remove();
    editor.seek(6_900_000);
    editor.markIn();
    editor.seek(DURATION);
    editor.remove();
    expect(parts()).toEqual([[600_000, 3_300_000], [4_200_000, 6_900_000]]);
    expect(editor.marked).toBeNull();
  });

  it("drops the mark that a new one contradicts", () => {
    editor.seek(10_000);
    editor.markIn();
    editor.seek(5_000);
    editor.markOut();
    expect(editor.marked).toEqual({ startMs: 0, endMs: 5_000 });
    editor.seek(8_000);
    editor.markIn();
    editor.seek(9_000);
    expect(editor.marked).toEqual({ startMs: 8_000, endMs: 9_000 });
  });

  it("removes the selected part when nothing is marked, and nothing otherwise", () => {
    open([[0, 1_000], [2_000, 3_000]]);
    editor.remove();
    expect(parts()).toHaveLength(2);
    editor.select(editor.segments[0].id);
    editor.remove();
    expect(parts()).toEqual([[2_000, 3_000]]);
    expect(editor.selected).toBeNull();
  });

  it("restores what was removed under the playhead", () => {
    open([[0, 1_000], [2_000, 3_000]]);
    expect(editor.canRestore).toBe(false);
    editor.seek(1_500);
    expect(editor.canRestore).toBe(true);
    editor.restore();
    expect(parts()).toEqual([[0, 3_000]]);
  });
});

describe("undo", () => {
  it("covers splitting, removing and joining", () => {
    editor.seek(1_000_000);
    editor.split();
    editor.select(editor.segments[0].id);
    editor.join();
    expect(parts()).toEqual([[0, DURATION]]);
    editor.undo();
    expect(parts()).toHaveLength(2);
    editor.undo();
    expect(parts()).toHaveLength(1);
    expect(editor.canUndo).toBe(false);
    editor.redo();
    expect(parts()).toHaveLength(2);
  });

  it("takes a whole drag back at once", () => {
    open([[0, 1_000_000]]);
    editor.beginDrag(editor.segments[0].id, "end");
    editor.dragTo(900_000, false);
    editor.dragTo(800_000, false);
    editor.endDrag();
    expect(parts()).toEqual([[0, 800_000]]);
    editor.undo();
    expect(parts()).toEqual([[0, 1_000_000]]);
  });

  it("takes a run of arrow presses on an edge back at once, per visit", () => {
    open([[0, 1_000_000]]);
    const { id } = editor.segments[0];
    editor.nudgeEdge(id, "end", -1);
    editor.nudgeEdge(id, "end", -1);
    editor.finishNudge();
    editor.nudgeEdge(id, "end", -1);
    expect(parts()).toEqual([[0, 999_880]]);
    editor.undo();
    expect(parts()).toEqual([[0, 999_920]]);
    editor.undo();
    expect(parts()).toEqual([[0, 1_000_000]]);
  });
});

describe("dragging an edge", () => {
  const drag = (to: number, snap = true) => {
    editor.beginDrag(editor.segments[0].id, "end");
    editor.dragTo(to, snap);
  };

  it("shows the frame under the edge, and leaves the playhead there", () => {
    open([[0, 1_000_000]]);
    drag(900_013, false);
    expect(player.shown.at(-1)).toBe(900_000);
    expect(editor.playheadMs).toBe(0);
    editor.endDrag();
    expect(editor.playheadMs).toBe(900_000);
  });

  it("goes back to where it was when cancelled", () => {
    open([[0, 1_000_000]]);
    editor.seek(5_000);
    drag(900_000, false);
    editor.cancelDrag();
    expect(parts()).toEqual([[0, 1_000_000]]);
    expect(player.shown.at(-1)).toBe(5_000);
    expect(editor.canUndo).toBe(false);
  });

  it("snaps to the playhead, a neighbour and the end of the video", () => {
    open([[0, 1_000_000], [2_000_000, 3_000_000]]);
    editor.seek(1_500_000);
    drag(1_510_000);
    expect(editor.snap).toEqual({ ms: 1_500_000, kind: "playhead" });
    expect(parts()[0]).toEqual([0, 1_500_000]);
    editor.dragTo(1_980_000, true);
    expect(parts()[0]).toEqual([0, 2_000_000]);
    editor.dragTo(1_510_000, false);
    expect(editor.snap).toBeNull();
    expect(parts()[0]).toEqual([0, 1_510_000]);
  });

  it("snaps to keyframes only once they can be told apart on screen", () => {
    const keyframes = Array.from({ length: 720 }, (_, i) => i * 10_000);
    open([[0, 1_000_000]], keyframes);
    expect(editor.shownKeyframes).toEqual([]);
    drag(903_000);
    expect(parts()[0]).toEqual([0, 903_000]);
    editor.cancelDrag();
    editor.showView({ startMs: 850_000, spanMs: 120_000 });
    drag(900_400);
    expect(editor.snap).toEqual({ ms: 900_000, kind: "keyframe" });
  });

  it("ignores undo half way through", () => {
    open([[0, 1_000_000]]);
    drag(900_000, false);
    editor.undo();
    editor.endDrag();
    expect(parts()).toEqual([[0, 900_000]]);
  });
});

describe("precision", () => {
  it("reaches any single frame of two hours by typing or with the arrows", () => {
    open([[0, DURATION]]);
    const { id } = editor.segments[0];
    editor.setEdge(id, "end", 5_025_040);
    expect(parts()).toEqual([[0, 5_025_040]]);
    editor.nudgeEdge(id, "end", 1);
    expect(parts()).toEqual([[0, 5_025_080]]);
    editor.setEdge(id, "end", DURATION + 9);
    expect(parts()).toEqual([[0, DURATION]]);
  });
});
