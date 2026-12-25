import { tick } from "svelte";

import { invokeLogged, reportError } from "../errorReporter";
import { format, t, translate } from "../i18n";
import { modLabel } from "../shortcuts";
import type { ActionResult, BatchJobStatus, FinalizedBatch, FrontendState } from "../types";
import { formatBytes } from "../utils";
import type { Jobs } from "./jobs.svelte";
import type { Notices } from "./notices.svelte";
import type { Preferences } from "./preferences.svelte";
import { queueProgress } from "./progress";

/// What the workspace needs from the mounted `VideoTrimPanel`.
export interface TrimPanelHandle {
  setStartToPlayhead: () => void;
  setEndToPlayhead: () => void;
  getTrimRange: () => { start: number; end: number } | null;
  resetAfterApply: () => void;
}

function emptyWorkspace(): FrontendState {
  return {
    current_index: 0,
    total: 0,
    sort_mode: "exif_date",
    scan_recursive: false,
    rename_mode: "free",
    recent_folders: [],
    favorite_folders: [],
    existing_subfolders: [],
    stats: { renamed: 0, trashed: 0, moved: 0, skipped: 0 },
    session_complete: false,
  };
}

/// The open folder: its queue as the backend reports it, and every action on
/// the current file.
export class Workspace {
  data = $state<FrontendState>(emptyWorkspace());
  renameValue = $state("");
  panelTab = $state<"rename" | "optimize">("rename");
  resumeBanner = $state(false);
  pendingTrim = $state(false);
  ffmpegAvailable = $state(true);
  actionInFlight = $state(false);
  /// Handles to the mounted elements, null while they are not on screen.
  renameInput = $state<HTMLInputElement | null>(null);
  video = $state<HTMLVideoElement | null>(null);
  trimPanel = $state<TrimPanelHandle | null>(null);

  readonly progress = $derived(queueProgress(this.data));
  /// A file is on screen and can be worked on.
  readonly ready = $derived.by(
    () =>
      !this.#preferences.showWelcome &&
      !!this.data.folder_path &&
      this.data.total > 0 &&
      !this.data.session_complete,
  );
  /// Jobs do not count: each one only holds its own files.
  readonly idle = $derived(!this.actionInFlight);
  readonly finished = $derived(
    !!this.data.folder_path && (!!this.data.session_complete || this.data.total === 0),
  );

  #jobs: Jobs;
  #preferences: Preferences;
  #notices: Notices;
  /// Settles when the last call that replaces `data` has been answered.
  #lastTurn: Promise<unknown> = Promise.resolve();
  #skipsInFlight = 0;
  /// A folder has been asked for since the app started.
  #opened = false;

  constructor(preferences: Preferences, notices: Notices, jobs: Jobs) {
    this.#preferences = preferences;
    this.#notices = notices;
    this.#jobs = jobs;
    jobs.finalize = (job) => this.#finalizeJob(job);
  }

  /// Ready to type the next name, unless a dialog is open: what is being typed
  /// there would end up in the name of the file.
  focusRename() {
    // After drawing, so that a dialog that has just closed does not count.
    void tick().then(() => {
      if (this.renameInput && !document.querySelector('[aria-modal="true"]')) {
        this.renameInput.focus();
      }
    });
  }

  /// Opens the folder of the last time, unless the user was quicker and has
  /// already asked for one.
  async resume(path: string) {
    if (this.#opened) return;
    this.#notices.show(t(this.#preferences.locale, "resumingFolder"));
    await this.open(path);
  }

  /// What the backend had when the app started. A folder asked for before the
  /// answer arrives is newer.
  start(state: FrontendState) {
    if (!this.#opened) this.data = state;
  }

  async open(path: string) {
    this.#opened = true;
    const state = await this.#inTurn(async () => {
      this.data = await invokeLogged<FrontendState>("open_folder", { path });
      return this.data;
    });
    // Opening a folder can repair what kept its jobs from being recorded.
    void this.#jobs.recordFinished();
    const { locale } = this.#preferences;
    this.resumeBanner = false;
    if (state.session_reset) {
      this.#notices.show(t(locale, "sessionPositionReset"), false, 6000);
    } else if (state.resume_from && state.total > 0) {
      this.resumeBanner = true;
    }

    if (state.subfolder_media_count && state.subfolder_media_count > 0) {
      this.#notices.show(
        format(locale, "subfolderMediaNotice", { count: state.subfolder_media_count }),
        false,
        8000,
      );
    }
    this.renameValue = "";
  }

  openDialog = async () => {
    const folder = await invokeLogged<string | null>("pick_folder");
    if (!folder) return;
    try {
      await this.open(folder);
      this.focusRename();
      await this.#notices.refreshErrorLog();
    } catch (error) {
      this.#notices.fail(error, 2200);
    }
  };

  save = () =>
    this.#run(async () => {
      const { locale } = this.#preferences;
      const hasArmed = !!this.data.armed_folder;
      const hasName = !!this.renameValue.trim();

      if (!hasArmed && !hasName) {
        this.#notices.show(t(locale, "writeName"), true, 5000);
        return;
      }

      const trim = await this.#applyPendingTrim();
      if (trim && !trim.success) return;

      if (hasArmed && !hasName) {
        this.#notices.show(t(locale, "armedMoveEmpty"));
      }

      await this.#act("rename_current", { name: this.renameValue }, trim);
    });

  trash = () => this.#run(() => this.#act("trash_current"));

  undo = () =>
    this.#run(async () => {
      this.#notices.trim = "";
      try {
        await this.#act("undo_last");
      } catch (error) {
        this.#notices.fail(error);
      }
    });

  trimVideo = (trimStart: number, trimEnd: number) =>
    this.#run(async () => {
      const result = await invokeLogged<ActionResult>("trim_current_video", {
        trimStart,
        trimEnd,
      });
      this.#applyResult(result);
      if (!result.success) return;
      this.#reloadTrimmedVideo();
      this.#notices.showTrim(
        format(this.#preferences.locale, "trim.applied", {
          size: formatBytes(result.state.item?.size_bytes ?? 0),
          key: modLabel("Z"),
        }),
      );
    });

  /// The file on screen is about to change.
  get skipping(): boolean {
    return this.#skipsInFlight > 0;
  }

  async skip(delta: number) {
    if (!this.idle) return;
    this.#notices.trim = "";
    this.#skipsInFlight += 1;
    const moved = await this.#replaceState("skip_current", { delta });
    this.#skipsInFlight -= 1;
    if (!moved) return;
    this.renameValue = "";
    if (!this.data.session_complete) this.focusRename();
  }

  /// The backend knows the dates that the order of the queue was waiting for.
  /// The file on screen stays, and so does what is being typed.
  settleQueue = () => this.#replaceState("settle_queue");

  trimStartHere = () => {
    this.panelTab = "rename";
    this.trimPanel?.setStartToPlayhead();
  };

  trimEndHere = () => {
    this.panelTab = "rename";
    this.trimPanel?.setEndToPlayhead();
  };

  restart = async () => {
    if (!(await this.#replaceState("restart_queue"))) return;
    this.resumeBanner = false;
    this.renameValue = "";
    if (this.data.total === 0) {
      this.#notices.show(t(this.#preferences.locale, "emptyQueue"));
    } else {
      this.focusRename();
    }
  };

  /// Goes back to the last file from the "you reached the end" card.
  keepReviewing = async () => {
    if (await this.#replaceState("dismiss_session_complete")) this.focusRename();
  };

  /// Returns false when the backend refused, with the reason already shown.
  armFolder(folder: string | null): Promise<boolean> {
    return this.#replaceState("set_armed_folder", { folder });
  }

  toggleFavorite = (folder: string) => this.#replaceState("toggle_favorite_folder", { folder });

  /// Sends the queue options edited in place on `data`.
  applyOptions(): Promise<boolean> {
    return this.#replaceState("set_options", {
      sortMode: this.data.sort_mode,
      scanRecursive: this.data.scan_recursive,
      renameMode: this.data.rename_mode,
    });
  }

  /// Records what a job did, so that it can be undone, and shows its files.
  async #finalizeJob(job: BatchJobStatus) {
    const shown = this.data.item;
    try {
      await this.#inTurn(async () => {
        const { state, notice } = await invokeLogged<FinalizedBatch>("finalize_batch_job", {
          jobId: job.job_id,
        });
        this.data = state;
        if (notice) this.#notices.showStorage(this.#preferences.locale, notice);
      });
    } catch (error) {
      // It is tried again later: see `Jobs.recordFinished`. The user already
      // knows that the disk of a discarded job is not there.
      if (job.waiting_for) return;
      this.#notices.fail(error);
      return;
    }
    job.finalized = true;
    const replaced = job.replacements.some((done) => shown?.paths.includes(done.original_path));
    if (replaced) this.#reloadTrimmedVideo();
  }

  /// Runs calls that replace `data` one after another. Sent together, their
  /// answers could arrive in another order and leave an old file on screen.
  #inTurn<T>(call: () => Promise<T>): Promise<T> {
    const turn = this.#lastTurn.then(call);
    this.#lastTurn = turn.catch(() => {});
    return turn;
  }

  #act(command: string, args?: Record<string, unknown>, trim?: ActionResult | null): Promise<void> {
    return this.#inTurn(async () => {
      this.#applyResult(await invokeLogged<ActionResult>(command, args), trim);
    });
  }

  async #replaceState(command: string, args?: Record<string, unknown>): Promise<boolean> {
    try {
      await this.#inTurn(async () => {
        this.data = await invokeLogged<FrontendState>(command, args);
      });
      return true;
    } catch (error) {
      this.#notices.fail(error);
      return false;
    }
  }

  /// One action at a time, and none while the next file is on its way: it would act on one the user has not seen.
  async #run(action: () => Promise<void>) {
    if (!this.idle || this.skipping) return;
    this.actionInFlight = true;
    try {
      await action();
    } finally {
      this.actionInFlight = false;
    }
  }

  /// `trim` is the one that was applied just before, as part of saving.
  #applyResult(result: ActionResult, trim?: ActionResult | null) {
    const { locale } = this.#preferences;
    this.data = result.state;
    // It was about the file before this action.
    if (result.success) this.#notices.trim = "";
    let message =
      result.success && trim
        ? t(locale, "trim.savedWithRename")
        : translate(locale, result.message_key, result.message_args);
    let duration = result.success ? 2200 : 8000;

    // Keyed off what the action was, not off the wording it produced.
    if (result.success && result.message_key === "action.trashed") {
      message = `${message} ${format(locale, "undoHint", { key: modLabel("Z") })}`;
      duration = 5000;
    }

    const notes = [...(trim?.notes ?? []), ...result.notes];
    if (notes.length > 0) {
      const sentence = /[.!?]$/.test(message) ? message : `${message}.`;
      message = [sentence, ...notes.map((key) => t(locale, key))].join(" ");
      duration = Math.max(duration, 6000);
    }

    if (result.undo_history_trimmed) {
      message = `${message} ${t(locale, "action.undoHistoryTrimmed")}`;
    }

    this.#notices.show(message, !result.success, duration);
    if (result.success) this.renameValue = "";
    this.focusRename();
    if (!result.success) {
      void reportError(result.message_key, {
        action: "command_result",
        args: result.message_args,
      });
    }
    void this.#notices.refreshErrorLog();
  }

  /// `null` when there was nothing to trim. A failure is already on screen,
  /// and nothing else should run on top of it.
  async #applyPendingTrim(): Promise<ActionResult | null> {
    const range = this.trimPanel?.getTrimRange();
    if (!range) return null;

    const result = await invokeLogged<ActionResult>("trim_current_video", {
      trimStart: range.start,
      trimEnd: range.end,
    });
    if (!result.success) {
      this.#applyResult(result);
      return result;
    }

    this.data = result.state;
    this.#reloadTrimmedVideo();
    return result;
  }

  #reloadTrimmedVideo() {
    this.video?.load();
    this.trimPanel?.resetAfterApply();
  }
}
