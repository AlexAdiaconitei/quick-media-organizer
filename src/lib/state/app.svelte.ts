import { listen } from "@tauri-apps/api/event";
import { createContext, tick } from "svelte";

import { initErrorReporting, invokeLogged, reportError } from "../errorReporter";
import { isProblem, jobName, jobOutcome } from "../batch";
import { format, t } from "../i18n";
import { getScreenshotMode } from "../screenshotDemo";
import { failSplash, removeSplash } from "../splash";
import type { BatchJobStatus, BatchSettings, BlockProgress, Bootstrap, MediaItem, StorageNotice } from "../types";
import { Batch } from "./batch.svelte";
import { applyScreenshotDemo } from "./demo";
import { FolderPickerState } from "./folderPicker.svelte";
import { Gallery } from "./gallery.svelte";
import { Home } from "./home.svelte";
import { Jobs } from "./jobs.svelte";
import { Notices } from "./notices.svelte";
import { Organizer } from "./organizer.svelte";
import { Preferences } from "./preferences.svelte";
import { Sound } from "./sound.svelte";
import { StoredFiles } from "./storedFiles.svelte";
import { VideoEditing, type EditorEntry } from "./videoEditing.svelte";
import { Updates } from "./updates.svelte";
import { Workspace } from "./workspace.svelte";

export type AppView = "home" | "workspace" | "grid" | "batch" | "editor";

/// Wires the areas together. Each area owns its state; this only holds what
/// spans several of them.
export class App {
  readonly notices = new Notices();
  readonly preferences = new Preferences(this.notices);
  /// Of the video under review, and of the one being edited.
  readonly reviewSound = new Sound(() => this.preferences.videoWithSound);
  readonly editorSound = new Sound(() => this.preferences.videoWithSound);
  readonly jobs = new Jobs();
  readonly workspace = new Workspace(this.preferences, this.notices, this.jobs);
  readonly batch = new Batch(this.workspace, this.jobs, this.preferences, this.notices);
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
  /// What was said about jobs that went wrong, until their list is opened.
  #aboutJobs: number[] = [];

  constructor() {
    this.jobs.onFinished = (job) => this.#tellFinished(job);
    this.jobs.onRepeated = (from, to) => {
      this.editing?.export.replaceJob(from.job_id, to.job_id);
    };
  }

  readonly view: AppView = $derived.by(() => {
    if (this.editing) return "editor";
    if (this.batch.open) return "batch";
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
      !!this.batch.replacing ||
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
    // By now the user may be using something else. Home answers to its keys
    // without it, and nothing is lit until one is pressed.
    if (this.view !== "home" && document.activeElement === document.body) this.focusMain();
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

  /// The editor says it itself about the video that is in it.
  #tellFinished(job: BatchJobStatus) {
    const { editing, jobs, notices } = this;
    if (job.kind === "cut" && editing?.path === job.items[0]?.source_path) return;
    if (job.cancelled) return;
    const { locale } = this.preferences;
    const about = { name: jobName(locale, job), outcome: jobOutcome(locale, job) };
    if (!job.items.some(isProblem)) {
      notices.show(format(locale, "jobs.finished", about), 5000);
    } else if (!jobs.panelOpen) {
      this.#aboutJobs.push(notices.problem(format(locale, "jobs.failed", about)));
    }
  }

  toggleJobs = () => {
    if (this.jobs.panelOpen) return this.closeJobs();
    this.jobs.openPanel();
    // The list says it better.
    this.#aboutJobs.splice(0).forEach(this.notices.dismiss);
  };

  closeJobs = () => {
    this.jobs.closePanel();
    if (this.jobs.button?.isConnected) this.jobs.button.focus();
    else this.focusMain();
  };

  /// Puts the keyboard back on the view once nothing covers it.
  focusMain = () => {
    if (this.editing) this.editing.root?.focus();
    else if (this.view === "batch") {
      (this.batch.browser.root ?? this.batch.root)?.focus({ preventScroll: true });
    }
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
    if (this.view === "grid") this.#showBatch(this.gallery.browser.selectedItems);
    else this.#showBatch();
  };

  /// What the buttons of the grid are for: the selection, or the file that the
  /// keyboard is on.
  optimizeTargets = () => this.#showBatch(this.organizer.targets);

  /// The file under review, with all the settings.
  optimizeCurrent = () => {
    const { item } = this.workspace.data;
    if (item) this.#showBatch([item], this.jobs.quickSettings);
  };

  #showBatch(items: readonly MediaItem[] = [], settings?: BatchSettings) {
    if (this.view === "batch" || !this.workspace.idle || this.workspace.skipping) return;
    if (this.view === "workspace") this.workspace.rememberVideo();
    void this.batch.show(items, settings);
    void tick().then(this.focusMain);
  }

  /// Back to where it was opened from. Jobs go on, and what was chosen stays.
  closeBatch = () => {
    this.batch.close();
    void tick().then(this.focusMain);
  };

  /// The keys 1 to 9: what is selected, or the file under review.
  moveToFavorite = (digit: number) => {
    const folder = this.organizer.favorite(digit);
    if (!folder) {
      const message = format(this.preferences.locale, "bulk.noFavoriteAt", { number: digit });
      this.notices.warn(message);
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

  /// What belongs to the open folder. Applying it reads the folder again.
  #folderOptions(): string {
    const { sort_mode, scan_recursive, rename_mode } = this.workspace.data;
    return [sort_mode, scan_recursive, rename_mode].join();
  }

  #optionsBefore = "";

  openOptions = () => {
    this.#optionsBefore = this.#folderOptions();
    // What it knew may be old by now.
    this.storedFiles.forget();
    this.showOptions = true;
  };

  closeOptions = async () => {
    this.showOptions = false;
    if (this.#folderOptions() !== this.#optionsBefore) await this.workspace.applyOptions();
  };

  openHelp = () => {
    this.showHelp = true;
  };

  closeHelp = () => {
    this.showHelp = false;
  };
}

export const [getApp, setApp] = createContext<App>();
