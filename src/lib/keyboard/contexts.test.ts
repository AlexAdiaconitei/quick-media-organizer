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

type Target = { id?: string; tagName: string; type?: string; chip?: boolean; row?: boolean };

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
      closest: (selector: string) =>
        (selector === ".kbd-chip" && target.chip) || (selector === ".workspace-open" && target.row)
          ? {}
          : null,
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

describe("on Home", () => {
  const ROW: Target = { tagName: "BUTTON", row: true };
  const SEARCH: Target = { id: "home-search", tagName: "INPUT", type: "search" };
  const folder = (id: string, last_opened_at: string) =>
    ({ id, name: id, path: id, pinned: false, availability: "available", last_opened_at }) as const;

  beforeEach(() => {
    vi.stubGlobal("document", { activeElement: null });
    app.workspace.data.folder_path = null;
    app.home.items = [folder("a", "1"), folder("b", "3"), folder("c", "2")];
  });

  it("goes through the folders, from the last one opened", async () => {
    expect(app.home.selected?.id).toBe("b");
    // Nothing is marked when the app opens: the first key only marks it.
    expect(app.home.marked).toBeUndefined();
    expect(press("Delete")).toBeNull();
    expect(press("F2")).toBeNull();
    expect(press("ArrowDown")).toBe("home.next");
    expect(app.home.marked?.id).toBe("b");
    expect(press("ArrowDown", ROW)).toBe("home.next");
    expect(app.home.selected?.id).toBe("c");
    expect(press("Home")).toBe("home.first");
    expect(press("ArrowUp")).toBe("home.previous");
    expect(app.home.selected?.id).toBe("a");
    expect(press("End")).toBe("home.last");
    expect(press("Enter")).toBe("home.open");
    await vi.waitFor(() => expect(backend.calls).toContain('open_workspace {"id":"c"}'));
  });

  it("removes only after asking, and renames", () => {
    press("ArrowDown");
    expect(press("Delete", ROW, { repeat: true })).toBeNull();
    expect(press("Delete", ROW)).toBe("home.remove");
    expect(app.notices.confirm).not.toBeNull();
    expect(backend.calls).toEqual([]);
    app.notices.confirm = null;
    expect(press("F2", ROW)).toBe("home.rename");
    expect(app.home.renamingId).toBe("b");
  });

  it("lets the search field edit its text and the list move", () => {
    for (const combo of ["Delete", "Home", "End", "F2", "?"]) {
      expect(press(combo, SEARCH), combo).toBeNull();
    }
    expect(press("ArrowDown", SEARCH)).toBe("home.next");
    app.home.query = "a";
    expect(press("Escape", SEARCH)).toBe("home.clearSearch");
    expect(press("Enter", SEARCH)).toBe("home.open");
    expect(press("Escape", SEARCH)).toBe("home.cancelOpening");
  });

  it("leaves other buttons and fields alone", () => {
    for (const combo of ["Enter", "Delete", "ArrowDown", "F2"]) {
      expect(press(combo, BUTTON), combo).toBeNull();
      expect(press(combo, { tagName: "INPUT", type: "text" }), combo).toBeNull();
    }
    // The row's own click opens it.
    expect(press("Enter", ROW)).toBeNull();
  });

  it("offers nothing that needs an open folder", () => {
    for (const combo of ["Ctrl+z", "Ctrl+d", "Ctrl+f", "ArrowRight"]) {
      expect(press(combo), combo).toBeNull();
    }
    expect(press("Ctrl+b")).toBe("batch.open");
    expect(press("Escape")).toBe("batch.close");
    expect(press("?")).toBe("home.help");
  });

  it("does nothing on an empty list", () => {
    app.home.items = [];
    for (const combo of ["Delete", "F2"]) expect(press(combo), combo).toBeNull();
    press("Enter");
    press("ArrowDown");
    expect(backend.calls).toEqual([]);
  });
});

describe("with something on top", () => {
  it("keeps the rules to help, options and batch, each closed before them", () => {
    app.preferences.showWelcome = true;
    expect(press("Ctrl+d")).toBeNull();
    // Its button does not have the focus when the app opens.
    expect(press("Enter")).toBe("welcome.start");
    app.preferences.showWelcome = true;
    expect(press("?")).toBe("welcome.help");
    expect(press("Escape")).toBe("help.close");
    expect(press("Ctrl+o")).toBe("welcome.options");
    expect(press("Escape")).toBe("options.close");
    expect(press("Ctrl+b")).toBe("welcome.batch");
    expect(press("Escape")).toBe("batch.close");
    expect(press("Escape")).toBe("welcome.close");
    expect(app.preferences.showWelcome).toBe(false);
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

  it("closes the list of jobs before what is under it", () => {
    app.openBatch();
    app.toggleJobs();
    expect(press("Ctrl+b")).toBeNull();
    expect(press("Escape")).toBe("jobs.close");
    expect(press("Escape")).toBe("batch.close");
  });

  it("keeps the keys of the batch away from the file under review", () => {
    app.openBatch();
    expect(app.view).toBe("batch");
    for (const combo of ["Ctrl+d", "Ctrl+z", "Delete", "ArrowRight", "Ctrl+f"]) {
      expect([null, "batch.search"], combo).toContain(press(combo));
    }
    expect(press("Ctrl+o")).toBe("batch.options");
    expect(press("Escape")).toBe("options.close");
    expect(press("Ctrl+b")).toBe("batch.close");
    expect(app.view).toBe("workspace");
  });

  it("leaves a pending question to its own handler", () => {
    app.notices.confirm = { message: "?", onConfirm: () => {} };
    app.preferences.showWelcome = true;
    expect(press("Escape")).toBeNull();
    expect(press("Ctrl+o")).toBeNull();
  });
});

describe("in the grid", () => {
  const files = ["a.jpg", "b.jpg"].map((name) => ({
    ...buildScreenshotVideoWorkspaceState().item!,
    id: name,
    paths: [name],
    file_name: name,
  }));

  beforeEach(() => {
    app.openGrid();
    app.gallery.browser.show(files);
    app.gallery.browser.cursor = "b.jpg";
    backend.calls.length = 0;
  });

  it.each([
    ["g", "grid.close"],
    ["Alt+g", "grid.close", "KeyG"],
    ["e", "grid.edit"],
    ["Enter", "grid.open"],
    ["Ctrl+f", "grid.search"],
    ["?", "grid.help"],
    ["ArrowDown", "grid.keys"],
    ["Ctrl+a", "grid.keys"],
    ["Escape", null],
    ["Ctrl+b", "batch.open"],
  ])("%s is %s", (combo, id, code = "") => {
    expect(press(combo, PAGE, { code })).toBe(id);
  });

  it.each(["Ctrl+ ", "[", "Alt+["])(
    "%s does nothing to the file under review",
    async (combo) => {
      press(combo);
      await Promise.resolve();
      expect(backend.calls).toEqual([]);
    },
  );

  it.each([
    ["1", "grid.favorite"],
    ["m", "grid.move"],
    ["Delete", "grid.trash"],
    ["Ctrl+d", "grid.trash"],
    ["F2", "grid.rename"],
    ["Ctrl+z", "grid.undo"],
  ])("%s is %s, but not while typing nor under a dialog", (combo, id) => {
    expect(press(combo)).toBe(id);
    app.organizer.rename = null;
    app.folderPicker.open = false;
    app.workspace.actionInFlight = false;

    const field = { tagName: "INPUT", type: "search" };
    if (combo !== "Ctrl+d" && combo !== "F2") expect(press(combo, field)).toBeNull();
    expect(press(combo, PAGE, { repeat: combo !== "Ctrl+z" ? true : undefined })).toBe(
      combo === "Ctrl+z" ? id : null,
    );
    app.workspace.actionInFlight = false;

    app.notices.confirm = { message: "?", onConfirm: () => {} };
    expect(press(combo)).toBeNull();
    app.notices.confirm = null;
    app.folderPicker.open = true;
    expect(press(combo)).toBeNull();
    app.folderPicker.open = false;
    app.showHelp = true;
    expect(press(combo)).toBeNull();
    app.showHelp = false;
    app.organizer.openRename();
    expect(press(combo)).toBeNull();
    app.organizer.closeRename();
    app.workspace.blockShown = true;
    expect(press(combo)).toBeNull();
  });

  it("deletes the file with the cursor, not the one under review", async () => {
    press("Delete");
    await Promise.resolve();
    expect(backend.calls).toEqual([
      'preview_block {"request":{"files":["b.jpg"],"action":{"kind":"trash"}}}',
    ]);
  });

  it("only lets the files that are moving be stopped", () => {
    app.workspace.blockShown = true;
    expect(press("Escape")).toBe("progress.cancel");
    expect(press("Escape")).toBeNull();
    expect(backend.calls).toEqual(["cancel_block"]);
  });

  it("reviews the file that has the cursor", async () => {
    press("Enter");
    await Promise.resolve();
    expect(backend.calls).toEqual(['go_to_file {"path":"b.jpg"}']);
  });

  it("leaves the keys to whoever has the focus", () => {
    expect(press("g", { tagName: "INPUT", type: "search" })).toBeNull();
    expect(press("Enter", BUTTON)).toBeNull();
    expect(press("ArrowDown", BUTTON)).toBeNull();
  });
});

describe("the keys of the favorite folders in the review", () => {
  it("only work when no name is being typed", () => {
    expect(press("1", RENAME)).toBeNull();
    expect(press("1", { tagName: "TEXTAREA" })).toBeNull();
    expect(press("Ctrl+1")).toBeNull();
    expect(press("0")).toBeNull();
    expect(press("1")).toBe("review.favorite");
    app.workspace.actionInFlight = false;
    expect(press("9", VIDEO)).toBe("review.favorite");
    app.folderPicker.open = true;
    expect(press("1")).toBeNull();
  });
});

describe("opening the grid", () => {
  it("is G, or Alt+G while a name is being typed", () => {
    expect(press("g", RENAME)).toBeNull();
    expect(app.view).toBe("workspace");
    expect(press("g", RENAME, { altKey: true, code: "KeyG" })).toBe("review.openGridAnywhere");
    expect(app.view).toBe("grid");
  });

  it("works from the end of the queue", () => {
    app.workspace.data.session_complete = true;
    expect(press("g")).toBe("review.openGrid");
    expect(app.view).toBe("grid");
  });
});

it("does not save with an Enter that is still held down", () => {
  expect(press("Enter", RENAME, { repeat: true })).toBeNull();
  expect(press("Enter", PAGE, { repeat: true })).toBeNull();
});
