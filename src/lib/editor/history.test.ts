import { describe, expect, it } from "vitest";

import { commit, createHistory, redo, undo } from "./history";

describe("history", () => {
  it("goes back and forward one change at a time", () => {
    let h = commit(commit(createHistory("a"), "b"), "c");
    h = undo(h);
    expect(h.present).toBe("b");
    h = undo(h);
    expect(h.present).toBe("a");
    expect(undo(h)).toBe(h);
    h = redo(redo(h));
    expect(h.present).toBe("c");
    expect(redo(h)).toBe(h);
  });

  it("forgets the undone changes once something new is done", () => {
    const h = commit(undo(commit(createHistory("a"), "b")), "c");
    expect(redo(h).present).toBe("c");
    expect(undo(h).present).toBe("a");
  });

  it("does not record a change that changed nothing", () => {
    const h = createHistory("a");
    expect(commit(h, "a")).toBe(h);
  });

  it("undoes a run of small steps with the same tag at once", () => {
    let h = createHistory(0);
    for (const value of [1, 2, 3]) h = commit(h, value, "edge");
    expect(undo(h).present).toBe(0);
  });

  it("starts a new run when the tag changes or after undoing", () => {
    let h = commit(commit(createHistory(0), 1, "x"), 2, "y");
    h = undo(h);
    expect(h.present).toBe(1);
    h = commit(h, 5, "x");
    expect(undo(h).present).toBe(1);
  });

  it("keeps a bounded number of steps", () => {
    let h = createHistory(0);
    for (let i = 1; i <= 500; i += 1) h = commit(h, i);
    for (let i = 0; i < 500; i += 1) h = undo(h);
    expect(h.present).toBe(300);
  });
});
