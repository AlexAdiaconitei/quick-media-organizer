import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { openPath } from "@tauri-apps/plugin-opener";
import { tick } from "svelte";

import { activeJob } from "../batch";
import { invokeLogged } from "../errorReporter";
import {
  filterWorkspaces,
  lastWorkspace,
  SEARCH_FROM,
  sortWorkspaces,
} from "../home";
import { format, t, translate } from "../i18n";
import type { BatchJobStatus, BatchProgressSummary, Bootstrap, WorkspaceInfo } from "../types";
import type { Notices } from "./notices.svelte";
import type { Preferences } from "./preferences.svelte";
import type { Workspace } from "./workspace.svelte";

const UNAVAILABLE = "storage.unavailable";
/// A disk that is waking up is asked again a few times, not forever.
const RECHECK_MS = 4000;
const RECHECKS = 3;
/// The batch panel closes a job that is over by itself; only one that stays
/// like that needs the user.
const JOB_SETTLE_MS = 1500;

/// The list of folders and what can be done from it.
export class Home {
  items = $state.raw<WorkspaceInfo[]>([]);
  query = $state("");
  /// Why the list could not be read, as a message key.
  problem = $state<string | null>(null);
  checking = $state(false);
  renamingId = $state<string | null>(null);
  menu = $state<{ id: string; x: number; y: number } | null>(null);
  dropping = $state(false);
  job = $state.raw<BatchJobStatus | null>(null);
  /// Handles to the mounted elements, null while they are not on screen.
  list = $state<HTMLElement | null>(null);
  searchField = $state<HTMLInputElement | null>(null);

  #selectedId = $state<string | null>(null);

  readonly searchable = $derived(this.items.length >= SEARCH_FROM || !!this.query);
  readonly shown = $derived(filterWorkspaces(this.items, this.query));
  readonly selected = $derived(
    this.shown.find(({ id }) => id === this.#selectedId) ?? lastWorkspace(this.shown),
  );

  #workspace: Workspace;
  #preferences: Preferences;
  #notices: Notices;
  /// Only the answer to the last question about the list counts.
  #asked = 0;
  #recheck: ReturnType<typeof setTimeout> | undefined;

  constructor(workspace: Workspace, preferences: Preferences, notices: Notices) {
    this.#workspace = workspace;
    this.#preferences = preferences;
    this.#notices = notices;
  }

  find(id: string | null | undefined): WorkspaceInfo | undefined {
    return this.items.find((workspace) => workspace.id === id);
  }

  /// Shows a list that does not say yet which folders are there.
  show(workspaces: WorkspaceInfo[]) {
    this.items = workspaces.map((workspace) => ({
      ...workspace,
      availability: this.find(workspace.id)?.availability ?? workspace.availability,
    }));
  }

  /// Asks for the list, looking at every folder.
  refresh = async (rechecks = RECHECKS) => {
    clearTimeout(this.#recheck);
    const asked = ++this.#asked;
    this.checking = true;
    try {
      const items = await invokeLogged<WorkspaceInfo[]>("list_workspaces");
      if (asked !== this.#asked) return;
      this.items = items;
      this.problem = null;
      if (rechecks > 0 && items.some(({ availability }) => availability === "unknown")) {
        this.#recheck = setTimeout(() => void this.refresh(rechecks - 1), RECHECK_MS);
      }
    } catch (error) {
      if (asked !== this.#asked) return;
      this.problem = String(error);
      // With a list on screen there is no other place to say it.
      if (this.items.length > 0) this.#notices.fail(error);
    } finally {
      if (asked === this.#asked) this.checking = false;
    }
  };

  /// Back from a workspace: its progress first, the disks when they answer.
  async enter(id: string | null | undefined) {
    this.query = "";
    this.#selectedId = id ?? null;
    try {
      const { workspaces } = await invokeLogged<Bootstrap>("get_bootstrap");
      this.show(workspaces);
    } catch {
      // `refresh` says what is wrong.
    }
    void this.refresh();
    this.focus();
  }

  select(workspace: WorkspaceInfo) {
    this.#selectedId = workspace.id;
  }

  /// Puts the keyboard on the selected folder, unless a dialog is open.
  focus = async () => {
    // After drawing, so that a dialog that has just closed does not count.
    await tick();
    const row = this.list?.querySelector<HTMLElement>(".workspace-open[tabindex='0']");
    if (!row || document.querySelector('[aria-modal="true"]')) return;
    row.focus();
    row.scrollIntoView({ block: "nearest" });
  };

  /// Same, but only if what had the keyboard is gone: the user may have moved
  /// on to something else.
  async #focusIfLost() {
    await tick();
    if (this.list && document.activeElement === document.body) await this.focus();
  }

  /// Moves the selection. From the search field, the focus stays there.
  move(to: "previous" | "next" | "first" | "last") {
    const { shown, selected } = this;
    if (!selected) return;
    const last = shown.length - 1;
    const at = shown.indexOf(selected);
    const target = {
      previous: Math.max(at - 1, 0),
      next: Math.min(at + 1, last),
      first: 0,
      last,
    }[to];
    this.select(shown[target]);
    if (document.activeElement !== this.searchField) void this.focus();
    else void tick().then(() => this.list?.querySelector(".selected")?.scrollIntoView({ block: "nearest" }));
  }

  open = async (workspace: WorkspaceInfo) => {
    if (this.#workspace.opening?.id === workspace.id) return;
    this.select(workspace);
    try {
      await this.#workspace.openKnown(workspace.id);
    } catch (error) {
      if (String(error) === UNAVAILABLE) this.#askToLocate(workspace);
      else this.#notices.fail(error);
      void this.refresh();
    }
  };

  cancelOpening = async () => {
    await this.#workspace.close();
    void this.focus();
  };

  #askToLocate(workspace: WorkspaceInfo) {
    this.items = this.items.map((item) =>
      item.id === workspace.id ? { ...item, availability: "unavailable" } : item,
    );
    this.#ask(
      this.#text("home.unavailableAsk", workspace, { path: workspace.path }),
      t(this.#preferences.locale, "home.locate"),
      () => void this.locate(workspace),
    );
  }

  togglePin = (workspace: WorkspaceInfo) =>
    this.#update(workspace, { pinned: !workspace.pinned });

  startRenaming = (workspace: WorkspaceInfo) => {
    this.select(workspace);
    this.renamingId = workspace.id;
  };

  /// `null` leaves the name as it was.
  finishRenaming = async (workspace: WorkspaceInfo, name: string | null) => {
    if (this.renamingId !== workspace.id) return;
    this.renamingId = null;
    void this.#focusIfLost();
    if (name === null || name.trim() === workspace.name) return;
    await this.#update(workspace, { name });
  };

  async #update(workspace: WorkspaceInfo, change: { name?: string; pinned?: boolean }) {
    this.select(workspace);
    try {
      const { name, pinned } = await invokeLogged<WorkspaceInfo>("update_workspace", {
        id: workspace.id,
        ...change,
      });
      this.items = sortWorkspaces(
        this.items.map((item) => (item.id === workspace.id ? { ...item, name, pinned } : item)),
      );
      // One that was on its way does not know about this change.
      if (this.checking) void this.refresh();
      void this.#focusIfLost();
    } catch (error) {
      this.#failed(error);
    }
  }

  reveal = async (workspace: WorkspaceInfo) => {
    try {
      await openPath(workspace.path);
    } catch {
      this.#askToLocate(workspace);
      void this.refresh();
    }
  };

  locate = async (workspace: WorkspaceInfo) => {
    this.select(workspace);
    const path = await this.#pickFolder();
    if (path) await this.#relocate(workspace, path, false);
    else void this.focus();
  };

  async #relocate(workspace: WorkspaceInfo, path: string, confirmed: boolean) {
    try {
      await invokeLogged<WorkspaceInfo>("relocate_workspace", {
        id: workspace.id,
        path,
        confirmed,
      });
      this.#notices.show(this.#text("home.relocated", workspace), false, 4000);
      void this.focus();
    } catch (error) {
      if (["storage.differentAlbum", "storage.otherSession"].includes(String(error))) {
        this.#askAgain(error, () => void this.#relocate(workspace, path, true));
        return;
      }
      this.#notices.fail(error);
    }
    void this.refresh();
  }

  remove = (workspace: WorkspaceInfo) => {
    this.select(workspace);
    this.#ask(
      this.#text("home.removeAsk", workspace),
      t(this.#preferences.locale, "home.remove"),
      () => void this.#remove(workspace, false),
    );
  };

  async #remove(workspace: WorkspaceInfo, confirmed: boolean) {
    try {
      await invokeLogged("remove_workspace", { id: workspace.id, confirmed });
    } catch (error) {
      if (String(error) === "storage.unusedSession") {
        this.#askAgain(error, () => void this.#remove(workspace, true));
      } else {
        this.#failed(error);
      }
      return;
    }
    // The next one takes its place, so that the keyboard stays where it was.
    const { shown } = this;
    const at = shown.findIndex(({ id }) => id === workspace.id);
    this.#selectedId = (shown[at + 1] ?? shown[at - 1])?.id ?? null;
    this.items = this.items.filter(({ id }) => id !== workspace.id);
    if (!this.shown.length) this.query = "";
    void this.refresh();
    void this.focus();
  }

  /// "Add folder…": on the list, without opening it.
  addFolder = async () => {
    const path = await this.#pickFolder();
    if (path) await this.add([path]);
  };

  /// `dropped` ones may be files, which cannot be on the list.
  async add(paths: string[], dropped = false) {
    this.#preferences.showWelcome = false;
    const { locale } = this.#preferences;
    let added: WorkspaceInfo | undefined;
    let message = "";
    let failure: string | null = null;
    for (const path of paths) {
      try {
        added = await invokeLogged<WorkspaceInfo>("add_workspace", { path });
        const known = !!this.find(added.id);
        message = this.#text(known ? "home.alreadyListed" : "home.added", added);
        const others = this.items.filter(({ id }) => id !== added?.id);
        this.items = sortWorkspaces([...others, added]);
      } catch (error) {
        const notFolder = dropped && String(error) === UNAVAILABLE;
        failure = t(locale, notFolder ? "home.dropNotFolder" : String(error));
      }
    }
    if (failure) this.#notices.fail(failure);
    else if (message) this.#notices.show(message, false, 4000);
    if (!added) return;
    this.query = "";
    this.select(added);
    void this.refresh();
    void this.focus();
  }

  /// Folders dropped from the file explorer, while `isActive` says so.
  async listenForDrops(isActive: () => boolean) {
    await getCurrentWebview().onDragDropEvent(({ payload }) => {
      this.dropping = isActive() && (payload.type === "enter" || payload.type === "over");
      if (payload.type === "drop" && isActive()) void this.add(payload.paths, true);
    });
  }

  /// Keeps `job` on the one that is running or waiting for the user.
  async followJob() {
    await Promise.all([
      listen<BatchProgressSummary>("batch://progress", ({ payload }) => {
        if (this.job?.job_id === payload.job_id) this.job = { ...this.job, ...payload };
        else void this.#refreshJob();
      }),
      listen("batch://done", () => void this.#refreshJob()),
    ]);
    await this.#refreshJob();
  }

  async #refreshJob() {
    let job = await activeJob();
    if (job && !job.running) {
      await new Promise((settled) => setTimeout(settled, JOB_SETTLE_MS));
      job = await activeJob();
    }
    this.job = job && !job.finalized ? job : null;
  }

  async #pickFolder(): Promise<string | null> {
    try {
      return await invokeLogged<string | null>("pick_folder");
    } catch (error) {
      this.#notices.fail(error);
      return null;
    }
  }

  #text(key: string, { name }: WorkspaceInfo, vars: Record<string, string> = {}): string {
    return format(this.#preferences.locale, key, { ...vars, name });
  }

  #ask(message: string, confirmLabel: string, onConfirm: () => void) {
    this.#notices.confirm = {
      message,
      confirmLabel,
      onConfirm: () => {
        this.#notices.confirm = null;
        onConfirm();
      },
      onCancel: () => void this.focus(),
    };
  }

  /// Some errors are questions: see i18n/storage.ts.
  #askAgain(error: unknown, onConfirm: () => void) {
    const { locale } = this.#preferences;
    this.#ask(translate(locale, String(error)), t(locale, "home.confirmGoOn"), onConfirm);
  }

  #failed(error: unknown) {
    this.#notices.fail(error);
    void this.refresh();
    void this.focus();
  }
}
