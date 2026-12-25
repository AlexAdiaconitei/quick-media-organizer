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

  it("is what the bar shows, minus what the current file cannot use", () => {
    const actions = (video: boolean, armed: boolean) =>
      barShortcuts("en", { video, armed }).map(({ action }) => action);
    const all = shortcutReference("en").map(({ action }) => action);

    expect(actions(true, true)).toEqual(all);
    expect(all.filter((action) => !actions(false, false).includes(action))).toEqual([
      "trimStart",
      "trimEnd",
      "edit",
      "cancel",
    ]);
  });
});
