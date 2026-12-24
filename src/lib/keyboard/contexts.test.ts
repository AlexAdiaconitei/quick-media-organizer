import { beforeEach, describe, expect, it, vi } from "vitest";

const backend = vi.hoisted(() => ({ calls: [] as string[] }));

vi.mock("../errorReporter", () => ({
  invokeLogged: async (command: string, args?: unknown) => {
    backend.calls.push(args ? `${command} ${JSON.stringify(args)}` : command);
    return new Promise(() => {});
  },
  reportError: async () => {},
  getErrorLog: async () => [],
  getErrorLogPath: async () => "",
  initErrorReporting: () => {},
}));

import { buildScreenshotVideoWorkspaceState } from "../screenshotDemo";
import { App } from "../state/app.svelte";
import { appShortcuts } from "./contexts";
import { createKeyHandler } from "./registry";

type Target = { id?: string; tagName: string; chip?: boolean };

const RENAME: Target = { id: "rename-input", tagName: "INPUT" };
const PAGE: Target = { tagName: "BODY" };

let app: App;

/// Sends a key such as "Ctrl+z" and returns the shortcut that took it.
function press(combo: string, target: Target = PAGE): string | null {
  const parts = combo === " " ? [" "] : combo.split("+");
  const event = {
    key: parts[parts.length - 1],
    ctrlKey: parts.includes("Ctrl"),
    shiftKey: parts.includes("Shift"),
    metaKey: false,
    altKey: false,
    preventDefault: () => {},
    target: {
      id: "",
      classList: { contains: () => false },
      closest: () => (target.chip ? {} : null),
      ...target,
    },
  } as unknown as KeyboardEvent;
  return createKeyHandler(appShortcuts(app))(event);
}

beforeEach(() => {
  vi.stubGlobal("navigator", { platform: "Win32", language: "en" });
  backend.calls.length = 0;
  app = new App();
  app.preferences.showWelcome = false;
  // An open folder on a video, saving into an armed folder.
  app.workspace.data = buildScreenshotVideoWorkspaceState();
});

describe("on a file", () => {
  it.each([
    ["Enter", "workspace.save"],
    ["ArrowRight", "workspace.next"],
    ["ArrowLeft", "workspace.previous"],
    ["Escape", "workspace.disarm"],
    ["?", "help.open"],
    ["Ctrl+z", "file.undo"],
    ["Ctrl+Shift+Z", "file.undo"],
    ["Ctrl+d", "file.trash"],
    ["Ctrl+f", "folderPicker.open"],
    ["Ctrl+o", "options.open"],
    ["Ctrl+b", "batch.open"],
    ["Ctrl+m", "metadata.toggle"],
    ["Ctrl+ ", "queue.skip"],
    ["x", null],
  ])("%s is %s", (combo, id) => {
    expect(press(combo)).toBe(id);
  });

  it("sends the action to the backend", () => {
    press("ArrowLeft");
    expect(backend.calls).toEqual(['skip_current {"delta":-1}']);
  });

  it("leaves plain keys to a focused button but not Ctrl shortcuts", () => {
    expect(press("Enter", { tagName: "BUTTON" })).toBeNull();
    expect(press("ArrowRight", { tagName: "VIDEO" })).toBeNull();
    expect(press("Enter", { tagName: "SPAN", chip: true })).toBeNull();
    expect(press("Ctrl+d", { tagName: "BUTTON" })).toBe("file.trash");
  });

  it("offers the trim keys only with the trim panel on screen", () => {
    expect(press("[")).toBeNull();

    const setEndToPlayhead = vi.fn();
    app.workspace.trimPanel = {
      setStartToPlayhead: vi.fn(),
      setEndToPlayhead,
      getTrimRange: () => null,
      resetAfterApply: vi.fn(),
    };
    app.workspace.panelTab = "optimize";

    expect(press("]")).toBe("trim.end");
    expect(setEndToPlayhead).toHaveBeenCalledOnce();
    expect(app.workspace.panelTab).toBe("rename");
  });

  it("ignores Escape when no folder is armed", () => {
    app.workspace.data.armed_folder = null;
    expect(press("Escape")).toBeNull();
  });
});

describe("while typing a name", () => {
  it("navigates with the arrows only while the field is empty", () => {
    expect(press("ArrowRight", RENAME)).toBe("rename.next");
    app.workspace.actionInFlight = false;
    app.workspace.renameValue = "beach";
    expect(press("ArrowRight", RENAME)).toBeNull();
    expect(press("ArrowLeft", RENAME)).toBeNull();
  });

  it("saves with Enter, disarms with Escape and keeps the rest as text", () => {
    expect(press("Enter", RENAME)).toBe("rename.save");
    expect(press("Escape", RENAME)).toBe("rename.disarm");
    expect(press("?", RENAME)).toBeNull();
    expect(press("[", RENAME)).toBeNull();
    expect(press("Ctrl+z", RENAME)).toBe("file.undo");
  });
});

describe("while something is running", () => {
  it("takes no file action during a job, but still opens panels", () => {
    app.jobs.running = true;
    for (const combo of ["Ctrl+z", "Ctrl+d", "Ctrl+f", "Enter", "ArrowRight"]) {
      expect(press(combo), combo).toBeNull();
    }
    expect(press("Ctrl+o")).toBe("options.open");
  });

  it("swallows the skip shortcut without skipping", () => {
    app.workspace.actionInFlight = true;
    expect(press("Ctrl+ ")).toBe("queue.skip");
    expect(backend.calls).toEqual([]);
  });
});

describe("without a folder", () => {
  it("only offers what does not need one", () => {
    app.workspace.data.folder_path = null;
    for (const combo of ["Ctrl+z", "Ctrl+d", "Ctrl+f", "Enter", "ArrowRight", "?"]) {
      expect(press(combo), combo).toBeNull();
    }
    expect(press("Ctrl+b")).toBe("batch.open");
  });
});

describe("with something on top", () => {
  it("keeps the welcome screen to help, options and batch", () => {
    app.preferences.showWelcome = true;
    expect(press("?")).toBe("welcome.help");
    expect(press("Ctrl+o")).toBe("welcome.options");
    expect(press("Ctrl+b")).toBe("welcome.batch");
    expect(press("Ctrl+d")).toBeNull();
    expect(press("Enter")).toBeNull();
  });

  it("gives the folder picker Escape and Enter, except in its own field", () => {
    app.folderPicker.open = true;
    expect(press("Ctrl+d")).toBeNull();
    expect(press("Enter", { id: "folder-picker-input", tagName: "INPUT" })).toBeNull();
    expect(press("Enter", { tagName: "BUTTON" })).toBeNull();
    expect(press("Enter")).toBe("folderPicker.confirm");
    expect(press("Escape")).toBe("folderPicker.close");
    expect(app.folderPicker.open).toBe(false);
  });

  it("closes options and help with Escape and blocks everything else", () => {
    app.showOptions = true;
    expect(press("Ctrl+d")).toBeNull();
    expect(press("Escape")).toBe("options.close");
    app.showHelp = true;
    expect(press("Enter")).toBeNull();
    expect(press("Escape")).toBe("help.close");
    expect(app.showHelp).toBe(false);
  });

  it("leaves the batch panel and a pending question to their own handlers", () => {
    app.jobs.panelOpen = true;
    expect(press("Escape")).toBeNull();
    app.jobs.panelOpen = false;
    app.notices.confirm = { message: "?", onConfirm: () => {} };
    app.preferences.showWelcome = true;
    expect(press("Escape")).toBeNull();
    expect(press("Ctrl+o")).toBeNull();
  });
});
