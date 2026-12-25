import { listen } from "@tauri-apps/api/event";
import { createContext } from "svelte";

import { initErrorReporting, invokeLogged, reportError } from "../errorReporter";
import { t, translate } from "../i18n";
import { getScreenshotMode } from "../screenshotDemo";
import type { Bootstrap, StorageNotice } from "../types";
import { applyScreenshotDemo } from "./demo";
import { FolderPickerState } from "./folderPicker.svelte";
import { Jobs } from "./jobs.svelte";
import { Notices } from "./notices.svelte";
import { Preferences } from "./preferences.svelte";
import { StoredFiles } from "./storedFiles.svelte";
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
  readonly folderPicker = new FolderPickerState(this.workspace, this.preferences, this.notices);
  readonly updates = new Updates(this.notices, this.preferences);
  readonly storedFiles = new StoredFiles(this.workspace, this.preferences, this.notices);
  readonly screenshotMode = getScreenshotMode();

  showOptions = $state(false);
  showHelp = $state(false);

  readonly view: AppView = $derived(
    this.preferences.showWelcome || !this.workspace.data.folder_path ? "home" : "workspace",
  );
  readonly sidebarLayout = $derived(
    this.preferences.layoutMode === "sidebar" && this.workspace.ready,
  );
  readonly workspaceDisabled = $derived(!this.workspace.ready || !this.workspace.idle);
  readonly chromeDisabled = $derived(
    this.preferences.showWelcome || this.workspace.actionInFlight,
  );

  start() {
    initErrorReporting();
    if (this.screenshotMode) {
      applyScreenshotDemo(this, this.screenshotMode);
      return;
    }
    this.#load().catch((error) => {
      void reportError(String(error), { phase: "startup" });
      this.notices.show(t(this.preferences.locale, "startupError"), true, 8000);
    });
  }

  async #load() {
    const { notices, preferences, workspace } = this;
    const settings = await preferences.load();
    // Before asking: from then on notices only arrive as events.
    await listen<StorageNotice>("storage-notice", ({ payload }) => this.#showNotice(payload));
    await listen("queue-dates-ready", () => void workspace.settleQueue());
    const bootstrap = await invokeLogged<Bootstrap>("get_bootstrap");
    workspace.start(bootstrap.state);
    await notices.refreshErrorLog();
    workspace.ffmpegAvailable = await invokeLogged<boolean>("check_ffmpeg");

    if (settings.last_folder_path) {
      try {
        await workspace.resume(settings.last_folder_path);
      } catch (error) {
        notices.fail(error);
      }
    }

    // Last, so that resuming a folder does not cover them.
    for (const notice of bootstrap.notices) this.#showNotice(notice);
    // By now the user may be using something else.
    if (document.activeElement === document.body) workspace.focusRename();
    preferences.startSaving();
    void this.updates.scheduleCheck();
  }

  #showNotice({ key, args }: StorageNotice) {
    this.notices.show(translate(this.preferences.locale, key, args), true, 12000);
  }

  async finishWelcome() {
    await this.preferences.finishWelcome();
    this.workspace.focusRename();
  }

  toggleMetadata = () => {
    this.preferences.showMetadata = !this.preferences.showMetadata;
  };

  openOptions = () => {
    // What it knew may be old by now.
    this.storedFiles.forget();
    this.showOptions = true;
  };

  closeOptions = async () => {
    this.showOptions = false;
    if (await this.workspace.applyOptions()) await this.preferences.save();
  };

  openHelp = () => {
    this.showHelp = true;
  };

  closeHelp = () => {
    this.showHelp = false;
  };
}

export const [getApp, setApp] = createContext<App>();
