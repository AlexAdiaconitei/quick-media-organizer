import { describe, expect, it } from "vitest";

import {
  farPieces,
  headerOf,
  madeShare,
  nextPiece,
  pieceAt,
  pieceFile,
  type LightStatus,
} from "./pieces";

const light = (changes: Partial<LightStatus> = {}): LightStatus => ({
  dir: "C:/cache/a.light",
  mime: "video/mp4",
  duration: 400,
  piece_seconds: 4,
  time_offset: 10,
  pieces: 100,
  ready: [[0, 100]],
  headers: [0],
  ...changes,
});

describe("nextPiece", () => {
  it("loads from the playhead on, and stops far enough", () => {
    const loaded = new Set<number>();
    for (let next = nextPiece(light(), loaded, 40.5); next !== null; ) {
      loaded.add(next);
      next = nextPiece(light(), loaded, 40.5);
    }
    expect([...loaded]).toEqual([10, 11, 12, 13, 14, 15, 16, 17]);
  });

  it("includes the piece before when the playhead is right on the edge", () => {
    expect(nextPiece(light(), new Set(), 40)).toBe(9);
  });

  it("waits for a piece that is not made instead of skipping it", () => {
    const partial = light({ ready: [[0, 3], [5, 9]] });
    expect(nextPiece(partial, new Set([1, 2]), 5)).toBeNull();
    expect(nextPiece(partial, new Set(), 21)).toBe(5);
  });

  it("never goes past the last one", () => {
    expect(nextPiece(light(), new Set([99]), 399)).toBeNull();
    expect(pieceAt(light(), 9999)).toBe(99);
    expect(pieceAt(light({ pieces: 0 }), 3)).toBe(0);
  });
});

it("drops what is far from the playhead", () => {
  expect(farPieces(light(), new Set([1, 14, 20, 32, 33]), 80)).toEqual([1, 14, 33]);
});

it("uses the closest header before each piece", () => {
  const made = light({ headers: [0, 12, 50] });
  expect([0, 11, 12, 49, 80].map((piece) => headerOf(made, piece))).toEqual([0, 0, 12, 12, 50]);
  expect(headerOf(light({ headers: [] }), 4)).toBeNull();
});

it("names files as the backend does and measures progress", () => {
  expect(pieceFile(light(), 12)).toBe("C:/cache/a.light/00012.m4s");
  expect(madeShare(light({ ready: [[0, 10], [20, 35]] }))).toBe(0.25);
});
