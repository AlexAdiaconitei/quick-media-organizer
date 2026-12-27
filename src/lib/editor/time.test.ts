import { describe, expect, it } from "vitest";

import { formatClock, formatPrecise, formatShort, frameAt, frameTime, lastFrameTime, parseTime, toFrame } from "./time";

const HOUR = 3_600_000;

describe("formatClock", () => {
  it("always shows hours, which the old trim panel left out", () => {
    expect(formatClock(0)).toBe("0:00:00");
    expect(formatClock(65_000)).toBe("0:01:05");
    expect(formatClock(2 * HOUR - 1)).toBe("1:59:59");
    expect(formatClock(12 * HOUR)).toBe("12:00:00");
  });
});

describe("formatShort", () => {
  it("leaves out the hours that are not there", () => {
    expect([0, 9.99, 65, 600, 3600, 36_061].map(formatShort)).toEqual([
      "0:00", "0:09", "1:05", "10:00", "1:00:00", "10:01:01",
    ]);
  });
});

describe("formatPrecise and parseTime", () => {
  it("read back what they write", () => {
    expect(formatPrecise(5_025_033)).toBe("1:23:45.033");
    expect(parseTime("1:23:45.033")).toBe(5_025_033);
  });

  it.each([
    ["45", 45_000],
    ["2:03", 123_000],
    ["90:00", 5_400_000],
    ["1:02:03,5", 3_723_500],
    [" 0:00:01.25 ", 1_250],
    ["0:00:00.0339", 34],
  ])("accepts %j", (text, ms) => {
    expect(parseTime(text)).toBe(ms);
  });

  it.each(["", "abc", "1:2:3:4", "1:75", "1:60:00", "-5", "1::2", "1.5:00", "."])(
    "rejects %j",
    (text) => {
      expect(parseTime(text)).toBeNull();
    },
  );
});

describe("frames", () => {
  it("place 29.97 fps frames on whole milliseconds", () => {
    expect([0, 1, 2, 3].map((n) => frameTime(n, 29.97))).toEqual([0, 33, 67, 100]);
  });

  it("find every frame again from its own time, across two hours", () => {
    for (const fps of [23.976, 25, 29.97, 59.94, 120]) {
      const total = Math.floor(7200 * fps);
      for (let n = 0; n < total; n += 997) {
        expect(frameAt(frameTime(n, fps), fps)).toBe(n);
      }
    }
  });

  it("move a time to the closest frame", () => {
    expect(toFrame(49, 25)).toBe(40);
    expect(toFrame(61, 25)).toBe(80);
  });

  it("know the last frame that can be shown", () => {
    expect(lastFrameTime(1_000, 25)).toBe(960);
    expect(lastFrameTime(1_010, 25)).toBe(1_000);
    expect(lastFrameTime(0, 25)).toBe(0);
  });
});
