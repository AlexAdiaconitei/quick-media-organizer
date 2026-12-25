import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import page from "../../../gh-pages/content/docs/keyboard.mdx?raw";
import { editorShortcuts } from "../editor/shortcuts";
import type { App } from "../state/app.svelte";
import { barShortcuts, shortcutReference } from "./reference";

const EDITOR = "## In the video editor";
const [beforeEditor, fromEditor] = page.split(EDITOR);
const [editorSection] = fromEditor.split(/^## /m);
/// The keys of each row of the tables, without what they do.
const rowsOf = (text: string) =>
  text
    .split(/\r?\n/)
    .filter((line) => line.startsWith("| <Key>"))
    .map((line) => [...line.split(" | ")[0].matchAll(/<Key>(.+?)<\/Key>/g)].map(([, key]) => key));
const afterwards = fromEditor.slice(editorSection.length);

const onPlatform = (platform: string) => vi.stubGlobal("navigator", { platform });
const keysOn = (platform: string) => {
  onPlatform(platform);
  return shortcutReference("en").map(({ keys }) => keys);
};

beforeEach(() => onPlatform("Win32"));
afterEach(() => vi.unstubAllGlobals());

describe("the list of shortcuts", () => {
  it("has the same rows as keyboard.mdx, on Windows and Mac", () => {
    const documented = rowsOf(beforeEditor + afterwards);

    const windows = keysOn("Win32");
    const mac = keysOn("MacIntel");
    const shown = windows.map((keys, row) => [...new Set([...keys, ...mac[row]])].sort());

    expect(documented.map((keys) => keys.sort())).toEqual(shown);
  });

  it("has every key of the editor in keyboard.mdx, and no other", () => {
    const names: Record<string, string> = { Space: " ", Esc: "Escape", "←": "ArrowLeft", "→": "ArrowRight" };
    const pressed = rowsOf(editorSection)
      .flat()
      .filter((keys) => !keys.startsWith("⌘"))
      .map((keys) => {
        const parts = keys.split("+");
        const key = parts.pop() ?? "";
        const [ctrlKey, shiftKey] = [parts.includes("Ctrl"), parts.includes("Shift")];
        return { keys, event: { key: names[key] ?? key, ctrlKey, shiftKey, target: null } as KeyboardEvent };
      });
    const editing = (clipping: boolean) =>
      editorShortcuts({ editing: { clipping, timeline: {}, clips: {} } } as unknown as App);
    const shortcuts = [...editing(false), ...editing(true)];

    const unknown = pressed.filter(({ event }) => !shortcuts.some(({ matches }) => matches(event)));
    expect(unknown.map(({ keys }) => keys)).toEqual([]);
    const missing = shortcuts.filter(({ matches }) => !pressed.some(({ event }) => matches(event)));
    expect(missing.map(({ id }) => id)).toEqual([]);
  });

  it("names the Delete key as the keyboard does", () => {
    const trash = (locale: "en" | "es") =>
      shortcutReference(locale).find(({ action }) => action === "trash")?.keys;
    expect(trash("en")).toEqual(["Ctrl+D", "Delete"]);
    expect(trash("es")).toEqual(["Ctrl+D", "Supr"]);
  });

  it("gives the bar only what the file on screen can use", () => {
    const actions = (context: { video: boolean; armed: boolean; first: boolean }) =>
      barShortcuts("en", context).map(({ action }) => action);
    const always = ["save", "folder", "trash", "next", "undo", "help"];

    expect(actions({ video: false, armed: false, first: true })).toEqual(always);
    expect(actions({ video: true, armed: true, first: false })).toEqual([
      ...["save", "folder", "trash", "previous", "next", "undo"],
      ...["trimStart", "trimEnd", "edit", "help", "cancel"],
    ]);
  });
});
