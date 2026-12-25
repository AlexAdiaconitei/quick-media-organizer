import { listen } from "@tauri-apps/api/event";
import { createContext, tick } from "svelte";

import { initErrorReporting, invokeLogged, reportError } from "../errorReporter";
import { format, t } from "../i18n";
import { getScreenshotMode } from "../screenshotDemo";
import { failSplash, removeSplash } from "../splash";
import type { BlockProgress, Bootstrap, MediaItem, StorageNotice } from "../types";
import { applyScreenshotDemo } from "./demo";
import { FolderPickerState } from "./folderPicker.svelte";
import { Gallery } from "./gallery.svelte";
import { Home } from "./home.svelte";
import { Jobs } from "./jobs.svelte";
import { Notices } from "./notices.svelte";
import { Organizer } from "./organizer.svelte";
import { Preferences } from "./preferences.svelte";
import { StoredFiles } from "./storedFiles.svelte";
import { VideoEditing, type EditorEntry } from "./videoEditing.svelte";
import { Updates } from "./updates.svelte";
import { Workspace } from "./workspace.svelte";

export type AppView = "home" | "workspace" | "grid" | "editor";

/// Wires the areas together. Each area owns its state; this only holds what
/// spans several of them.
export class App {
  readonly notices = new Notices();
  readonly preferences = new Preferences(this.notices);
  readonly jobs = new Jobs();
  readonly workspace = new Workspace(this.preferences, this.notices, this.jobs);
  readonly home = new Home(this.workspace, this.preferences, this.notices, this.jobs);
  readonly gallery = new Gallery(this.workspace, this.notices);
  readonly folderPicker = new FolderPickerState(this.workspace, this.preferences, this.notices);
  readonly organizer: Organizer = new Organizer(
    this.workspace,
    this.gallery,
    this.folderPicker,
    this.preferences,
    this.notices,
    () => this.focusMain(),
  );
  readonly updates = new Updates(this.notices, this.preferences);
  readonly storedFiles = new StoredFiles(this.workspace, this.preferences, this.notices);
  readonly screenshotMode = getScreenshotMode();

  /// False until the backend has said what there is. Nothing is drawn before:
  /// the splash of app.html is still on screen.
  started = $state(false);
  showOptions = $state(false);
  showHelp = $state(false);
  /// The video in the editor, on top of whatever was on screen.
  editing = $state.raw<VideoEditing | null>(null);
  #stopFollowing = () => {};

  readonly view: AppView = $derived.by(() => {
    if (this.editing) return "editor";
    if (this.preferences.showWelcome || !this.workspace.data.folder_path) return "home";
    return this.workspace.gridOpen ? "grid" : "workspace";
  });
  /// One file is on screen, to be renamed, moved or deleted.
  readonly reviewing = $derived(this.view === "workspace" && this.workspace.ready);
  readonly sidebarLayout = $derived(
    this.preferences.layoutMode === "sidebar" && this.reviewing,
  );
  readonly workspaceDisabled = $derived(!this.workspace.ready || !this.workspace.idle);
  readonly chromeDisabled = $derived(this.workspace.actionInFlight);
  /// Something is on top of the view.
  readonly covered = $derived(
    this.showOptions ||
      this.showHelp ||
      this.jobs.panelOpen ||
      this.folderPicker.open ||
      !!this.organizer.rename ||
      this.workspace.blockShown ||
      this.updates.dialogOpen ||
      !!this.editing?.export.open ||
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
    await listen<BlockProgress>("block-progress", ({ payload }) => workspace.followBlock(payload));
    await listen("queue-dates-ready", () => void workspace.settleQueue());
    await listen("window-closing", () => void this.#confirmClosing());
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

  /// The window closes once this is answered. If the cuts could not be saved,
  /// the backend says so and leaves it open.
  async #confirmClosing() {
    const saved = (await this.editing?.leave()) ?? true;
    await invokeLogged("confirm_closing", { saved });
  }

  #showNotice(notice: StorageNotice) {
    this.notices.showStorage(this.preferences.locale, notice);
  }

  /// Puts the keyboard back on the view once nothing covers it.
  focusMain = () => {
    if (this.editing) this.editing.root?.focus();
    else if (this.view === "home") void this.home.focus();
    else if (this.view === "grid") this.gallery.browser.root?.focus({ preventScroll: true });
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

  /// The whole folder, on the file that was being reviewed.
  openGrid = () => {
    const { workspace } = this;
    if (this.view !== "workspace" || !workspace.idle || workspace.skipping) return;
    workspace.rememberVideo();
    this.gallery.enter();
    workspace.gridOpen = true;
    void tick().then(this.focusMain);
  };

  /// Back to the file that was being reviewed, whatever was looked at since.
  closeGrid = () => {
    this.workspace.gridOpen = false;
    void tick().then(this.focusMain);
  };

  /// Reviews a file of the grid.
  review = async (item: MediaItem | null) => {
    if (!item) return;
    if (await this.workspace.goTo(item.paths[0])) this.closeGrid();
    // The list was old.
    else void this.gallery.refresh();
  };

  /// Everything, or only what is selected in the grid.
  openBatch = () => {
    if (this.view === "grid") this.jobs.openForMany(this.gallery.browser.selectedItems);
    else this.jobs.openPanel();
  };

  /// The keys 1 to 9: what is selected, or the file under review.
  moveToFavorite = (digit: number) => {
    const folder = this.organizer.favorite(digit);
    if (!folder) {
      const message = format(this.preferences.locale, "bulk.noFavoriteAt", { number: digit });
      this.notices.show(message, true, 5000);
    } else if (this.view === "grid") void this.organizer.moveTo(folder);
    else void this.workspace.moveCurrent(folder);
  };

  editFromGrid = (item: MediaItem | null) => {
    if (item?.is_video) this.editVideo(item.paths[0]);
  };

  /// Opens any video in the editor, from any screen. No workspace is needed.
  editVideo = (path: string, entry: EditorEntry = {}) => {
    this.editing?.close();
    const editing: VideoEditing = new VideoEditing(path, entry, this.jobs, (output) => {
      // The user may have left, or gone on to another video.
      if (this.editing === editing) this.editVideo(output, { replaced: true });
    });
    this.editing = editing;
  };

  /// The file being reviewed, where it was and with what is marked to trim.
  editCurrent = () => {
    const { workspace } = this;
    const path = workspace.data.item?.is_video && workspace.data.item.paths[0];
    if (!path || !workspace.ready || !workspace.idle || workspace.skipping) return;
    const range = workspace.trimPanel?.getTrimRange();
    this.editVideo(path, {
      atMs: (workspace.video?.currentTime ?? 0) * 1000,
      keep: range && { startMs: range.start * 1000, endMs: range.end * 1000 },
    });
  };

  pickVideo = async () => {
    try {
      const path = await invokeLogged<string | null>("pick_video");
      if (path) this.editVideo(path);
    } catch (error) {
      this.notices.fail(error);
    }
  };

  /// Back to where the video was opened from. The cuts are already saved, or
  /// the user is asked first.
  leaveEditor = async () => {
    const { editing } = this;
    if (!editing) return;
    if ((await editing.leave()) || this.editing !== editing) {
      this.#closeEditor(editing);
      return;
    }
    const { locale } = this.preferences;
    this.notices.confirm = {
      message: t(locale, "editor.leaveUnsaved"),
      confirmLabel: t(locale, "editor.leaveAnyway"),
      onConfirm: () => {
        this.notices.confirm = null;
        this.#closeEditor(editing);
      },
      onCancel: () => editing.root?.focus(),
    };
  };

  #closeEditor(editing: VideoEditing) {
    editing.close();
    if (this.editing !== editing) return;
    // It may be on screen again.
    if (!this.workspace.gridOpen) {
      this.workspace.resumeVideo = {
        path: editing.path,
        seconds: (editing.timeline?.playheadMs ?? 0) / 1000,
      };
    }
    this.editing = null;
    void tick().then(this.focusMain);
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
