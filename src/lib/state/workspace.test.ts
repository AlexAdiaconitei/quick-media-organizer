import { beforeEach, describe, expect, it, vi } from "vitest";

const backend = vi.hoisted(() => ({
  pending: [] as { command: string; answer: (value: unknown) => void }[],
}));

vi.mock("../errorReporter", () => ({
  invokeLogged: (command: string) =>
    new Promise((answer) => backend.pending.push({ command, answer })),
  reportError: async () => {},
  getErrorLog: async () => [],
  getErrorLogPath: async () => "",
  initErrorReporting: () => {},
}));

vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {} }));

import { buildScreenshotWorkspaceState } from "../screenshotDemo";
import type { FrontendState } from "../types";
import { App } from "./app.svelte";

let app: App;

/// Lets everything that is not waiting for the backend finish.
const settle = () => new Promise((done) => setTimeout(done));
const at = (index: number, extra: Partial<FrontendState> = {}): FrontendState => ({
  ...buildScreenshotWorkspaceState(),
  current_index: index,
  ...extra,
});
const commands = () => backend.pending.map(({ command }) => command);

/// The backend answers its calls newest first, the worst order for the screen.
async function answerNewestFirst(states: FrontendState[]) {
  for (const state of states) {
    await settle();
    backend.pending.pop()?.answer(state);
  }
  await settle();
}

beforeEach(() => {
  vi.stubGlobal("navigator", { platform: "Win32", language: "en" });
  backend.pending.length = 0;
  app = new App();
  app.workspace.data = at(10);
});

describe("saving with a pending trim", () => {
  it("says what the trim left out", async () => {
    const result = (message_key: string, notes: string[]) => ({
      success: true,
      message_key,
      message_args: {},
      undo_history_trimmed: false,
      notes,
      state: at(10),
    });
    app.workspace.trimPanel = {
      getTrimRange: () => ({ start: 0, end: 3 }),
      resetAfterApply: () => {},
    } as unknown as typeof app.workspace.trimPanel;
    app.workspace.renameValue = "goal";

    void app.workspace.save();
    await settle();
    expect(commands()).toEqual(["trim_current_video"]);
    backend.pending.pop()?.answer(result("action.trimmed", ["action.trimTracksDropped"]));
    await settle();
    backend.pending.pop()?.answer(result("action.renamed", []));
    await settle();

    expect(app.notices.message).toBe(
      "Trimmed and saved. Extra data tracks, such as sensor data, were not included.",
    );
  });
});

describe("quick key presses", () => {
  it("two arrows end on the file the backend has active", async () => {
    void app.workspace.skip(1);
    void app.workspace.skip(1);
    await settle();

    // Had both been sent, the second would answer 12 before the first one's 11.
    const sent = backend.pending.length;
    await answerNewestFirst(sent === 2 ? [at(12), at(11)] : [at(11), at(12)]);

    expect(app.workspace.data.current_index).toBe(12);
  });

  it("a late answer does not bring back a cancelled folder or an old file", async () => {
    void app.workspace.skip(1);
    void app.workspace.armFolder(null);
    await settle();
    expect(commands()).toEqual(["skip_current"]);

    backend.pending.pop()?.answer(at(11));
    await settle();
    expect(commands()).toEqual(["set_armed_folder"]);
  });

  it("no action hits a file that is not on screen yet", async () => {
    void app.workspace.skip(1);
    void app.workspace.trash();
    await answerNewestFirst([at(11)]);
    expect(commands()).toEqual([]);

    void app.workspace.trash();
    await settle();
    expect(commands()).toEqual(["trash_current"]);
  });

  it("a refused call does not block the next ones", async () => {
    const failing = app.workspace.skip(1);
    await settle();
    backend.pending.pop()?.answer(Promise.reject(new Error("no")));
    await failing;

    void app.workspace.skip(1);
    await answerNewestFirst([at(11)]);
    expect(app.workspace.data.current_index).toBe(11);
  });
});

describe("the dates of the album arriving", () => {
  it("waits for the action on its way and keeps what is being typed", async () => {
    app.workspace.renameValue = "beach";
    void app.workspace.skip(1);
    void app.workspace.settleQueue();
    await settle();
    expect(commands()).toEqual(["skip_current"]);

    backend.pending.pop()?.answer(at(11));
    await settle();
    expect(commands()).toEqual(["settle_queue"]);
    app.workspace.renameValue = "sea";
    backend.pending.pop()?.answer(at(4));
    await settle();

    expect(app.workspace.data.current_index).toBe(4);
    expect(app.workspace.renameValue).toBe("sea");
  });
});

describe("opening a folder while the app starts", () => {
  it("is not undone by the state from before", async () => {
    void app.start();
    const answer = async (command: string, value: unknown) => {
      await settle();
      const [call] = backend.pending.splice(commands().indexOf(command), 1);
      expect(call?.command).toBe(command);
      call.answer(value);
    };
    void app.workspace.open("C:/new");
    await settle();

    // The folder first, if it was already asked for.
    if (commands().includes("open_folder")) await answer("open_folder", at(3));
    await answer("get_bootstrap", {
      settings: { first_run_completed: true },
      state: at(0, { folder_path: null }),
      workspaces: [],
      notices: [],
    });
    await settle();
    if (commands().includes("open_folder")) await answer("open_folder", at(3));
    await settle();

    expect(app.workspace.data.current_index).toBe(3);
    expect(app.workspace.data.folder_path).toBeTruthy();
  });
});

describe("where the next file comes from", () => {
  const act = async (run: () => unknown) => {
    void run();
    await settle();
    backend.pending.pop()?.answer({
      success: true,
      message_key: "action.renamed",
      message_args: {},
      undo_history_trimmed: false,
      notes: [],
      state: at(10),
    });
    await settle();
    backend.pending.length = 0;
  };

  it("undoing brings each file back from the side it left by", async () => {
    const { workspace } = app;
    workspace.renameValue = "goal";
    await act(() => workspace.save());
    expect(workspace.arrival.from).toBe("next");
    await act(() => workspace.trash());

    await act(() => workspace.undo());
    expect(workspace.arrival.from).toBe("below");
    await act(() => workspace.undo());
    expect(workspace.arrival.from).toBe("above");
    // What was done before opening it is not known.
    await act(() => workspace.undo());
    expect(workspace.arrival.from).toBeNull();
  });

  it("notices when there is nothing before the first one", () => {
    app.workspace.data = at(0);
    void app.workspace.skip(1);
    expect(app.workspace.arrival).toEqual({ from: "next", pulls: 0 });
    void app.workspace.skip(-1);
    expect(app.workspace.arrival).toEqual({ from: "back", pulls: 1 });
  });
});
