import { listen } from "@tauri-apps/api/event";
import { createContext, tick } from "svelte";

import { initErrorReporting, invokeLogged, reportError } from "../errorReporter";
import { getScreenshotMode } from "../screenshotDemo";
import { failSplash, removeSplash } from "../splash";
import type { Bootstrap, StorageNotice } from "../types";
import { applyScreenshotDemo } from "./demo";
import { FolderPickerState } from "./folderPicker.svelte";
import { Home } from "./home.svelte";
import { Jobs } from "./jobs.svelte";
import { Notices } from "./notices.svelte";
import { Preferences } from "./preferences.svelte";
import { Updates } from "./updates.svelte";
import { Workspace } from "./workspace.svelte";

/// `editor` has no screen yet; the page is where it gets mounted.
export type AppView = "home" | "workspace" | "editor";

/// Wires the areas together. Each area owns its state; this only holds what
/// spans several of them.
export class App {
  readonly notices = new Notices();
  readonly preferences = new Preferences(this.notices);
  readonly jobs = new Jobs();
  readonly workspace = new Workspace(this.preferences, this.notices, this.jobs);
  readonly home = new Home(this.workspace, this.preferences, this.notices, this.jobs);
  readonly folderPicker = new FolderPickerState(this.workspace, this.preferences, this.notices);
  readonly updates = new Updates(this.notices, this.preferences);
  readonly screenshotMode = getScreenshotMode();

  /// False until the backend has said what there is. Nothing is drawn before:
  /// the splash of app.html is still on screen.
  started = $state(false);
  showOptions = $state(false);
  showHelp = $state(false);
  #stopFollowing = () => {};

  readonly view: AppView = $derived(
    this.preferences.showWelcome || !this.workspace.data.folder_path ? "home" : "workspace",
  );
  readonly sidebarLayout = $derived(
    this.preferences.layoutMode === "sidebar" && this.workspace.ready,
  );
  readonly workspaceDisabled = $derived(!this.workspace.ready || !this.workspace.idle);
  readonly chromeDisabled = $derived(this.workspace.actionInFlight);
  /// Something is on top of the view.
  readonly covered = $derived(
    this.showOptions ||
      this.showHelp ||
      this.jobs.panelOpen ||
      this.updates.dialogOpen ||
      !!this.notices.confirm,
  );

  start() {
    initErrorReporting();
    if (this.screenshotMode) {
      applyScreenshotDemo(this, this.screenshotMode);
      void this.#reveal();
      return;
    }
    this.#load().catch((error) => {
      void reportError(String(error), { phase: "startup" });
      failSplash();
    });
  }

  stop() {
    this.#stopFollowing();
  }

  async #load() {
    const { home, jobs, notices, preferences, workspace } = this;
    // Before asking: from then on notices only arrive as events.
    await listen<StorageNotice>("storage-notice", ({ payload }) => this.#showNotice(payload));
    await listen("queue-dates-ready", () => void workspace.settleQueue());
    const bootstrap = await invokeLogged<Bootstrap>("get_bootstrap");
    preferences.apply(bootstrap.settings);
    workspace.start(bootstrap.state);
    home.show(bootstrap.workspaces);
    if (!bootstrap.settings.first_run_completed && bootstrap.workspaces.length === 0) {
      preferences.introduce();
    }
    await this.#reveal();

    preferences.startSaving();
    for (const notice of bootstrap.notices) this.#showNotice(notice);
    // None of this holds up the first screen, nor each other.
    this.#stopFollowing = jobs.follow();
    void home.refresh();
    const inBackground = [
      notices.refreshErrorLog(),
      workspace.checkFfmpeg(),
      home.listenForDrops(() => this.view === "home" && !this.covered),
    ];
    for (const work of inBackground) {
      work.catch((error) => void reportError(String(error), { phase: "startup" }));
    }
    void this.updates.scheduleCheck();
  }

  /// Swaps the splash for the first view, already drawn.
  async #reveal() {
    this.started = true;
    await tick();
    removeSplash();
    // By now the user may be using something else.
    if (document.activeElement === document.body) this.focusMain();
  }

  #showNotice(notice: StorageNotice) {
    this.notices.showStorage(this.preferences.locale, notice);
  }

  /// Puts the keyboard back on the view once nothing covers it.
  focusMain = () => {
    if (this.view === "home") void this.home.focus();
    else this.workspace.focusRename();
  };

  closeWelcome = () => {
    this.preferences.showWelcome = false;
    this.focusMain();
  };

  goHome = async () => {
    const id = this.workspace.data.workspace_id;
    if (await this.workspace.close()) await this.home.enter(id);
  };

  toggleMetadata = () => {
    this.preferences.showMetadata = !this.preferences.showMetadata;
  };

  openOptions = () => {
    this.showOptions = true;
  };

  closeOptions = async () => {
    this.showOptions = false;
    this.focusMain();
    if (await this.workspace.applyOptions()) await this.preferences.save();
  };

  openHelp = () => {
    this.showHelp = true;
  };

  closeHelp = () => {
    this.showHelp = false;
    this.focusMain();
  };
}

export const [getApp, setApp] = createContext<App>();
