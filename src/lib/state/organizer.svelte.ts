import { tick } from "svelte";

import { invokeLogged } from "../errorReporter";
import { sortGallery } from "../gallery";
import { format, t } from "../i18n";
import type { BlockAction, BlockPreview, BlockRequest, MediaItem, UsedFile } from "../types";
import type { FolderPickerState } from "./folderPicker.svelte";
import type { Gallery } from "./gallery.svelte";
import type { Notices } from "./notices.svelte";
import type { Preferences } from "./preferences.svelte";
import type { Workspace } from "./workspace.svelte";

const PANEL_KEY = "qmo-folder-panel";
/// How many files in use a question names.
const NAMED = 3;
/// While the user types a name.
const PREVIEW_DELAY = 150;

/// What a request would do, without the files that jobs are using.
interface Plan {
  request: BlockRequest;
  preview: BlockPreview;
  used: UsedFile[];
}

function wasPanelOpen(): boolean {
  try {
    return localStorage.getItem(PANEL_KEY) !== "closed";
  } catch {
    return true;
  }
}

/// The selection on its way to a folder.
export interface FileDrag {
  count: number;
  x: number;
  y: number;
  folder: string | null;
}

/// Doing the same to many files of the grid.
export class Organizer {
  panelOpen = $state(wasPanelOpen());
  drag = $state.raw<FileDrag | null>(null);
  rename = $state.raw<BulkRename | null>(null);
  /// The files that the next action is for: the selection, or the one that the
  /// keyboard is on. In the order that they have on screen.
  readonly targets = $derived.by((): readonly MediaItem[] => {
    const { browser } = this.#gallery;
    if (browser.selectedItems.length === 0) return browser.cursorItem ? [browser.cursorItem] : [];
    return sortGallery(browser.selectedItems, browser.sort, browser.descending);
  });

  #workspace: Workspace;
  #gallery: Gallery;
  #folderPicker: FolderPickerState;
  #preferences: Preferences;
  #notices: Notices;
  #focusMain: () => void;
  /// The question that is being prepared: another action replaces it.
  #tickets = 0;

  constructor(
    workspace: Workspace,
    gallery: Gallery,
    folderPicker: FolderPickerState,
    preferences: Preferences,
    notices: Notices,
    focusMain: () => void,
  ) {
    this.#workspace = workspace;
    this.#gallery = gallery;
    this.#folderPicker = folderPicker;
    this.#preferences = preferences;
    this.#notices = notices;
    this.#focusMain = focusMain;
  }

  togglePanel = () => {
    this.panelOpen = !this.panelOpen;
    localStorage.setItem(PANEL_KEY, this.panelOpen ? "open" : "closed");
  };

  favorite(digit: number): string | null {
    return this.#workspace.data.favorite_folders[digit - 1] ?? null;
  }

  moveTo = (folder: string) => this.#start({ kind: "move", folder });

  trash = () => this.#start({ kind: "trash" });

  /// Asks for the folder, which can be a new one.
  chooseFolder = () => {
    if (this.targets.length === 0 || !this.#workspace.idle) return;
    this.#folderPicker.choose({
      title: this.#count("bulk.moveTitle", this.targets.length),
      onChoose: (folder) => void this.moveTo(folder),
      onClose: this.#focusMain,
    });
  };

  openRename = () => {
    if (this.targets.length === 0 || !this.#workspace.idle) return;
    const files = this.targets.map((item) => item.id);
    const hidden = this.#hidden();
    this.rename = new BulkRename(hidden, (action) => this.#plan({ files, action }));
  };

  closeRename = () => {
    this.rename?.stop();
    this.rename = null;
    void tick().then(this.#focusMain);
  };

  applyRename = async () => {
    const plan = this.rename?.plan;
    if (!plan || plan.preview.count === 0) return;
    this.closeRename();
    await this.#run(plan);
  };

  undo = () => this.#workspace.undo();

  /// How many of the files are not in sight. They count all the same, and the
  /// user has to know.
  #hidden(): number {
    return this.#gallery.browser.selectedOutOfSight;
  }

  /// `key` for one file and `key` + "Many" for the rest.
  #count(key: string, count: number, args: Record<string, string | number> = {}): string {
    const { locale } = this.#preferences;
    return format(locale, count === 1 ? key : `${key}Many`, { count, ...args });
  }

  async #plan(request: BlockRequest): Promise<Plan> {
    const preview = await invokeLogged<BlockPreview>("preview_block", { request });
    const used = preview.in_use;
    if (used.length === 0) return { request, preview, used };
    const busy = new Set(used.map(({ id }) => id));
    const rest = { ...request, files: request.files.filter((id) => !busy.has(id)) };
    return {
      request: rest,
      preview: await invokeLogged<BlockPreview>("preview_block", { request: rest }),
      used,
    };
  }

  /// Goes ahead, or asks first if there is something that the user may not
  /// know.
  async #start(action: BlockAction) {
    const { locale } = this.#preferences;
    const files = this.targets.map((item) => item.id);
    if (files.length === 0 || !this.#workspace.idle) return;
    const ticket = ++this.#tickets;
    const hidden = this.#hidden();
    let plan: Plan;
    try {
      plan = await this.#plan({ files, action });
    } catch (error) {
      this.#notices.fail(error);
      return;
    }
    if (ticket !== this.#tickets || this.#notices.confirm) return;
    const { count, unchanged } = plan.preview;
    if (count === 0) {
      const key = plan.used.length > 0 ? "bulk.allInUse" : unchanged > 0 ? "bulk.nothing" : "";
      if (key) this.#notices.show(t(locale, key), true, 6000);
      return;
    }

    const isTrash = action.kind === "trash";
    if (hidden === 0 && plan.used.length === 0 && !(isTrash && count > 1)) {
      await this.#run(plan);
      return;
    }
    const question =
      action.kind === "move"
        ? this.#count("bulk.askMove", count, { folder: action.folder })
        : this.#count("bulk.askTrash", count);
    this.#notices.confirm = {
      message: [question, ...this.warnings(hidden, plan.used)].join(" "),
      confirmLabel: this.#count(isTrash ? "bulk.trash" : "bulk.move", count),
      careful: isTrash,
      onConfirm: () => {
        this.#notices.confirm = null;
        this.#focusMain();
        void this.#run(plan);
      },
      onCancel: this.#focusMain,
    };
  }

  /// What the user cannot see on the screen.
  warnings(hidden: number, used: UsedFile[]): string[] {
    const { locale } = this.#preferences;
    const sentences = [];
    if (hidden > 0) sentences.push(this.#count("bulk.hidden", hidden));
    if (used.length > 0) {
      const names = used.slice(0, NAMED).map(({ name }) => name);
      if (used.length > NAMED) names.push("…");
      sentences.push(format(locale, "bulk.inUse", { names: names.join(", ") }));
    }
    return sentences;
  }

  async #run({ request, preview }: Plan) {
    const { browser } = this.#gallery;
    const next = this.#nextOf(new Set(request.files));
    const done = await this.#workspace.runBlock(request, preview.signature);
    if (!done) return;
    if (request.action.kind === "rename") {
      // They are the same files under other names.
      const names = new Map(preview.names.map(({ id, to_id }) => [id, to_id]));
      const renamed = (id: string) => names.get(id) ?? id;
      browser.selected = new Set([...browser.selected].map(renamed));
      if (browser.cursor !== null) browser.cursor = renamed(browser.cursor);
    } else {
      browser.clearSelection();
      browser.cursor = next;
    }
  }

  /// Where the keyboard goes on: the first file after the cursor that stays.
  #nextOf(leaving: ReadonlySet<string>): string | null {
    const { browser } = this.#gallery;
    const at = Math.max(0, browser.positionOf(browser.cursor));
    const stays = (item: MediaItem) => !leaving.has(item.id);
    const next = browser.shown.slice(at).find(stays) ?? browser.shown.slice(0, at).findLast(stays);
    return next?.id ?? null;
  }

  /// Follows the pointer until it is released over a folder, or anywhere.
  startDrag = (event: PointerEvent) => {
    if (!this.#workspace.idle) return;
    this.panelOpen = true;
    const listening = new AbortController();
    const { signal } = listening;
    const follow = ({ clientX: x, clientY: y }: PointerEvent) => {
      const row = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-folder]");
      this.drag = {
        count: this.targets.length,
        x,
        y,
        folder: row?.dataset.folder ?? null,
      };
    };
    const stop = (released: PointerEvent) => {
      listening.abort();
      const folder = this.drag?.folder;
      this.cancelDrag();
      if (released.type === "pointerup" && folder) void this.moveTo(folder);
    };
    this.#stopDrag = () => listening.abort();
    window.addEventListener("pointermove", follow, { signal });
    window.addEventListener("pointerup", stop, { signal });
    window.addEventListener("pointercancel", stop, { signal });
    window.addEventListener("blur", this.cancelDrag, { signal });
    follow(event);
  };

  #stopDrag = () => {};

  cancelDrag = () => {
    this.#stopDrag();
    this.drag = null;
  };

}

/// The dialog that names many files with a counter.
export class BulkRename {
  base = $state("");
  start = $state<number | null>(1);
  /// Null while there is no answer for what is written.
  plan = $state.raw<Plan | null>(null);
  error = $state("");

  readonly hidden: number;
  #ask: (action: BlockAction) => Promise<Plan>;
  #waiting: ReturnType<typeof setTimeout> | undefined;
  #tickets = 0;

  constructor(hidden: number, ask: (action: BlockAction) => Promise<Plan>) {
    this.hidden = hidden;
    this.#ask = ask;
  }

  /// After each change of what is written.
  refresh = () => {
    this.stop();
    this.plan = null;
    this.error = "";
    if (!this.base.trim() || !Number.isInteger(this.start) || this.start! < 0) return;
    this.#waiting = setTimeout(() => void this.#preview(), PREVIEW_DELAY);
  };

  stop() {
    clearTimeout(this.#waiting);
    this.#tickets += 1;
  }

  async #preview() {
    const ticket = ++this.#tickets;
    try {
      const plan = await this.#ask({ kind: "rename", base: this.base, start: this.start! });
      if (ticket === this.#tickets) this.plan = plan;
    } catch (error) {
      if (ticket === this.#tickets) this.error = String(error);
    }
  }
}
