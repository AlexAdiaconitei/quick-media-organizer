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

import { buildScreenshotBatchJob, buildScreenshotVideoWorkspaceState } from "../screenshotDemo";
import { App } from "../state/app.svelte";
import { appShortcuts } from "./contexts";
import { createKeyHandler } from "./registry";

type Target = { id?: string; tagName: string; type?: string; chip?: boolean };

const RENAME: Target = { id: "rename-input", tagName: "INPUT" };
const PAGE: Target = { tagName: "BODY" };
const VIDEO: Target = { tagName: "VIDEO" };
const BUTTON: Target = { tagName: "BUTTON" };

let app: App;

function showTrimPanel() {
  const panel = {
    setStartToPlayhead: vi.fn(),
    setEndToPlayhead: vi.fn(),
    getTrimRange: () => null,
    resetAfterApply: vi.fn(),
  };
  app.workspace.trimPanel = panel;
  return panel;
}

/// Sends a key such as "Ctrl+z" and returns the shortcut that took it.
function press(
  combo: string,
  target: Target = PAGE,
  init: Partial<KeyboardEvent> = {},
): string | null {
  const parts = combo === " " ? [" "] : combo.split("+");
  const event = {
    key: parts[parts.length - 1],
    ctrlKey: parts.includes("Ctrl"),
    shiftKey: parts.includes("Shift"),
    metaKey: false,
    altKey: parts.includes("Alt"),
    getModifierState: () => false,
    preventDefault: () => {},
    target: {
      id: "",
      classList: { contains: () => false },
      closest: () => (target.chip ? {} : null),
      ...target,
    },
    ...init,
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
    ["Escape", "review.disarm"],
    ["Delete", "review.trash"],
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

  it("sends the action to the backend", async () => {
    press("ArrowLeft");
    await Promise.resolve();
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

    const { setEndToPlayhead } = showTrimPanel();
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

describe("Delete", () => {
  it.each([
    ["the page", PAGE],
    ["the video", VIDEO],
    ["a button", BUTTON],
    ["a trim handle", { tagName: "INPUT", type: "range" }],
  ])("deletes with the focus on %s", async (_, target) => {
    expect(press("Delete", target)).toBe("review.trash");
    await Promise.resolve();
    expect(backend.calls).toEqual(["trash_current"]);
  });

  it("edits text wherever there is some to edit", () => {
    app.workspace.renameValue = "beach";
    expect(press("Delete", RENAME)).toBeNull();
    expect(press("Delete", { tagName: "INPUT", type: "number" })).toBeNull();
    expect(press("Delete", { tagName: "TEXTAREA" })).toBeNull();
  });

  // The name field takes the focus on every file, so an empty one is not typing.
  it("deletes from an empty name field", () => {
    expect(press("Delete", RENAME)).toBe("rename.trash");
  });

  it("does nothing while held down or combined with other keys", () => {
    for (const target of [PAGE, RENAME]) {
      expect(press("Delete", target, { repeat: true })).toBeNull();
      expect(press("Shift+Delete", target)).toBeNull();
      expect(press("Ctrl+Delete", target)).toBeNull();
      expect(press("Alt+Delete", target)).toBeNull();
    }
  });

  it("is not available with a dialog on top", () => {
    app.updates.dialogOpen = true;
    expect(press("Delete", BUTTON)).toBeNull();
    app.updates.dialogOpen = false;
    app.showHelp = true;
    expect(press("Delete", BUTTON)).toBeNull();
  });
});

describe("trim keys", () => {
  beforeEach(() => void showTrimPanel());

  it.each([PAGE, VIDEO, BUTTON])("work with the focus on $tagName", (target) => {
    expect(press("[", target)).toBe("trim.start");
    expect(press("]", target)).toBe("trim.end");
  });

  it("are text in the name field, where Alt sets the points", () => {
    expect(press("[", RENAME)).toBeNull();
    expect(press("]", RENAME)).toBeNull();
    expect(press("Alt+[", RENAME)).toBe("trim.startAnywhere");
    expect(press("Alt+]", RENAME)).toBe("trim.endAnywhere");
    expect(press("Alt+[", VIDEO)).toBe("trim.startAnywhere");
  });

  // On a Spanish layout "[" is AltGr plus the key right of P, and that key
  // alone types a dead accent. AltGr may also be reported as Ctrl+Alt.
  it("work on a Spanish keyboard", () => {
    const altGr = { code: "BracketLeft", getModifierState: (key: string) => key === "AltGraph" };
    expect(press("[", VIDEO, altGr)).toBe("trim.start");
    expect(press("[", RENAME, altGr)).toBeNull();
    expect(press("Ctrl+Alt+[", VIDEO, { code: "BracketLeft" })).toBe("trim.start");
    expect(press("Ctrl+Alt+[", RENAME, { code: "BracketLeft" })).toBeNull();
    expect(press("Alt+Dead", RENAME, { code: "BracketLeft" })).toBe("trim.startAnywhere");
    expect(press("Alt++", RENAME, { key: "+", code: "BracketRight" })).toBe("trim.endAnywhere");
  });

  // Option is how a Spanish Mac types "[", so there it stays text.
  it("leave the name field able to type a bracket on a Mac", () => {
    vi.stubGlobal("navigator", { platform: "MacIntel", language: "es" });
    expect(press("Alt+[", RENAME, { code: "BracketLeft" })).toBeNull();
    expect(press("Alt+[", VIDEO, { code: "BracketLeft" })).toBe("trim.startAnywhere");
    expect(press("Alt+\u201c", RENAME, { code: "BracketLeft" })).toBe("trim.startAnywhere");
  });
});

describe("the armed folder", () => {
  it.each([PAGE, VIDEO, BUTTON])("is cancelled by Escape from $tagName", (target) => {
    expect(press("Escape", target)).toBe("review.disarm");
  });

  it("stays when Escape was already used to close something", () => {
    expect(press("Escape", PAGE, { defaultPrevented: true })).toBeNull();
    expect(press("Escape", RENAME, { defaultPrevented: true })).toBeNull();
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
  it("keeps organizing during a job", () => {
    app.jobs.list = [buildScreenshotBatchJob()];
    expect(app.jobs.running).toBe(true);
    expect(app.workspaceDisabled).toBe(false);
    for (const [combo, id] of [
      ["Ctrl+z", "file.undo"],
      ["Ctrl+f", "folderPicker.open"],
      ["ArrowRight", "workspace.next"],
    ]) {
      app.workspace.actionInFlight = false;
      expect(press(combo), combo).toBe(id);
      app.folderPicker.open = false;
    }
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
