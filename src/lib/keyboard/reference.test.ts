import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import page from "../../../gh-pages/content/docs/keyboard.mdx?raw";
import { barShortcuts, shortcutReference } from "./reference";

const onPlatform = (platform: string) => vi.stubGlobal("navigator", { platform });
const keysOn = (platform: string) => {
  onPlatform(platform);
  return shortcutReference("en").map(({ keys }) => keys);
};

beforeEach(() => onPlatform("Win32"));
afterEach(() => vi.unstubAllGlobals());

describe("the list of shortcuts", () => {
  it("has the same rows as keyboard.mdx, on Windows and Mac", () => {
    const documented = page
      .split(/\r?\n/)
      .filter((line) => line.startsWith("| <Key>"))
      .map((line) => [...line.split(" | ")[0].matchAll(/<Key>(.+?)<\/Key>/g)].map(([, key]) => key));

    const windows = keysOn("Win32");
    const mac = keysOn("MacIntel");
    const shown = windows.map((keys, row) => [...new Set([...keys, ...mac[row]])].sort());

    expect(documented.map((keys) => keys.sort())).toEqual(shown);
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
