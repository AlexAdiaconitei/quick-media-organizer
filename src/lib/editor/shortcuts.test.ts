import { beforeEach, describe, expect, it, vi } from "vitest";

import { createKeyHandler } from "../keyboard/registry";
import { TimelineEditor } from "./editor.svelte";
import { timelineShortcuts } from "./shortcuts";

let editor: TimelineEditor;

function press(combo: string, tagName = "DIV"): string | null {
  const parts = combo === " " ? [" "] : combo.split("+");
  const event = {
    key: parts.at(-1),
    ctrlKey: parts.includes("Ctrl"),
    shiftKey: parts.includes("Shift"),
    altKey: parts.includes("Alt"),
    metaKey: false,
    preventDefault: () => {},
    target: { tagName },
  } as unknown as KeyboardEvent;
  return createKeyHandler(timelineShortcuts(editor))(event);
}

beforeEach(() => {
  vi.stubGlobal("navigator", { platform: "Win32" });
  editor = new TimelineEditor({ durationMs: 60_000, fps: 25 });
  editor.resize(1_000);
  editor.seek(10_000);
});

describe("timeline keys", () => {
  it("moves by frames and by seconds", () => {
    press("ArrowRight");
    expect(editor.playheadMs).toBe(10_040);
    press("Shift+ArrowLeft");
    expect(editor.playheadMs).toBe(9_040);
  });

  it("plays with space, J, K and L", () => {
    press(" ");
    expect(editor.rate).toBe(1);
    press("l");
    expect(editor.rate).toBe(2);
    press("k");
    expect(editor.rate).toBe(0);
    press("J");
    expect(editor.rate).toBe(-1);
  });

  it("marks, removes, undoes and redoes", () => {
    press("i");
    editor.seek(20_000);
    press("o");
    press("Delete");
    expect(editor.segments).toHaveLength(2);
    press("Ctrl+z");
    expect(editor.segments).toHaveLength(1);
    press("Ctrl+Shift+Z");
    expect(editor.segments).toHaveLength(2);
  });

  it("splits with S, but not with Ctrl+S", () => {
    expect(press("Ctrl+s")).toBeNull();
    press("s");
    expect(editor.segments).toHaveLength(2);
  });

  it("clears the marks with Escape, and otherwise leaves the key to others", () => {
    expect(press("Escape")).toBeNull();
    press("i");
    press("Escape");
    expect(editor.hasMarks).toBe(false);
  });

  it("leaves typing alone, and space to a focused button", () => {
    expect(press("s", "INPUT")).toBeNull();
    expect(press("Ctrl+z", "INPUT")).toBeNull();
    expect(press(" ", "BUTTON")).toBeNull();
    expect(press("s", "BUTTON")).toBe("timeline.split");
  });
});
