import { afterEach, beforeEach, expect, it, vi } from "vitest";

import { Notices, noticeText } from "./notices.svelte";

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

const errors = (notices: Notices) => notices.errors.map(({ text }) => text);

it("gives a repeated message all its time", () => {
  const notices = new Notices();
  notices.show("Trimmed", 6000);
  vi.advanceTimersByTime(3000);
  notices.show("Undone", 2200);
  vi.advanceTimersByTime(2000);
  notices.show("Trimmed", 6000);
  vi.advanceTimersByTime(5999);
  expect(notices.message).toBe("Trimmed");
  vi.advanceTimersByTime(1);
  expect(notices.message).toBe("");
});

it("keeps every error until it is closed, whatever is said later", () => {
  const notices = new Notices();
  notices.fail("storage.saveFailed");
  notices.problem("Disk away");
  notices.show("Renamed");
  expect(notices.message).toBe("Renamed");
  vi.advanceTimersByTime(3_600_000);
  expect(notices.passing).toBeNull();
  expect(errors(notices)).toEqual(["storage.saveFailed", "Disk away"]);

  notices.dismiss(notices.errors[0].id);
  expect(errors(notices)).toEqual(["Disk away"]);
});

it("says a repeated error once, as the newest", () => {
  const notices = new Notices();
  for (const text of ["one", "two", "one"]) notices.problem(text);
  expect(errors(notices)).toEqual(["two", "one"]);
});

it("adds what to do to an error that is not a message of the app", () => {
  const notices = new Notices();
  notices.fail("storage.unknownWorkspace");
  notices.fail("os error 1450");
  const [known, foreign] = notices.errors.map((notice) => noticeText("en", notice));
  expect(known).toBe("This folder is no longer on the list. Add it again to use it.");
  expect(foreign).toMatch(/os error 1450.*Try again/s);
});
