import { expect, it } from "vitest";

import { queueProgress } from "./progress";

const stats = { renamed: 0, trashed: 2, moved: 1, skipped: 9 };

it("counts files that left the queue as already behind", () => {
  expect(queueProgress({ current_index: 1, total: 7, stats })).toEqual({
    current: 5,
    total: 10,
    percent: 50,
  });
});

it("never runs past the end, nor divides by an empty queue", () => {
  const none = { renamed: 0, trashed: 0, moved: 0, skipped: 0 };
  expect(queueProgress({ current_index: 3, total: 3, stats: none }).percent).toBe(100);
  expect(queueProgress({ current_index: 0, total: 0, stats: none })).toEqual({
    current: 0,
    total: 0,
    percent: 0,
  });
});
