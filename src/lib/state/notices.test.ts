import { afterEach, beforeEach, expect, it, vi } from "vitest";

import { Notices } from "./notices.svelte";

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

it("gives a repeated message all its time", () => {
  const notices = new Notices();
  notices.show("Trimmed", false, 6000);
  vi.advanceTimersByTime(3000);
  notices.show("Undone", false, 2200);
  vi.advanceTimersByTime(2000);
  notices.show("Trimmed", false, 6000);
  vi.advanceTimersByTime(5999);
  expect(notices.message).toBe("Trimmed");
  vi.advanceTimersByTime(1);
  expect(notices.message).toBe("");
});

it("keeps a message without an end, whatever was shown before", () => {
  const notices = new Notices();
  notices.show("Working", false, 1000);
  notices.show("Working", false, 0);
  vi.advanceTimersByTime(5000);
  expect(notices.message).toBe("Working");
});
