import { tick } from "svelte";

import { invokeLogged, reportError } from "../errorReporter";
import { format, t, translate } from "../i18n";
import { modLabel } from "../shortcuts";
import type {
  ActionResult,
  BatchJobStatus,
  BlockProgress,
  BlockRequest,
  FinalizedBatch,
  FrontendState,
} from "../types";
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

/// Where the file on screen comes from. What is saved leaves upwards, what is
/// deleted downwards, and undoing brings it back from that same side.
export interface Arrival {
  from: "next" | "back" | "above" | "below" | null;
  /// How many times the user has tried to go before the first one.
  pulls: number;
}

/// A block that takes less than this shows nothing.
const BLOCK_DELAY = 250;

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
  /// A folder is on its way. What is open is about to be replaced.
  /// `id` is null if it is not on the list yet.
  opening = $state.raw<{ id: string | null } | null>(null);
  /// Handles to the mounted elements, null while they are not on screen.
  renameInput = $state<HTMLInputElement | null>(null);
  video = $state<HTMLVideoElement | null>(null);
  trimPanel = $state<TrimPanelHandle | null>(null);

  /// Where the editor left a video, for when it is on screen again.
  resumeVideo: { path: string; seconds: number } | null = null;
  /// Same for what was marked to trim.
  #resumeTrim: { path: string; start: number; end: number } | null = null;

  /// How far the files that are being moved are, or put back.
  block = $state.raw<BlockProgress | null>(null);
  /// It is taking long enough to say so.
  blockShown = $state(false);
  cancellingBlock = $state(false);
  #blockTimer: ReturnType<typeof setTimeout> | undefined;

  /// The whole folder is on screen instead of one file.
  gridOpen = $state(false);

  arrival = $state<Arrival>({ from: null, pulls: 0 });
  /// The sides that undoing brings files back from, the last one at the end.
  #left: Arrival["from"][] = [];

  /// Only the first time that the video is shown.
  takeResumeTime = (path: string): number => {
    const seconds = this.resumeVideo?.path === path ? this.resumeVideo.seconds : 0;
    this.resumeVideo = null;
    return seconds;
  };

  takeResumeTrim = (path: string): { start: number; end: number } | null => {
    const range = this.#resumeTrim?.path === path ? this.#resumeTrim : null;
    this.#resumeTrim = null;
    return range;
  };

  /// Before the video leaves the screen for a while.
  rememberVideo() {
    const path = this.data.item?.is_video && this.data.item.paths[0];
    if (!path || !this.video) return;
    this.resumeVideo = { path, seconds: this.video.currentTime };
    const range = this.trimPanel?.getTrimRange();
    this.#resumeTrim = range ? { path, ...range } : null;
  }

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
  readonly idle = $derived(!this.actionInFlight && !this.opening);
  readonly finished = $derived(
    !!this.data.folder_path && (!!this.data.session_complete || this.data.total === 0),
  );

  #jobs: Jobs;
  #preferences: Preferences;
  #notices: Notices;
  /// Settles when the last call that replaces `data` has been answered.
  #lastTurn: Promise<unknown> = Promise.resolve();
  #skipsInFlight = 0;
  #openings = 0;
  /// A job was recorded while a folder was opening, which may not know it.
  #missedJob = false;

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

  /// What the backend had when the app started. A folder asked for before the
  /// answer arrives is newer.
  start(state: FrontendState) {
    if (this.#openings === 0) this.data = state;
  }

  /// Any folder, on the list or not. False if another opening replaced it.
  open(path: string): Promise<boolean> {
    return this.#open(null, "open_folder", { path });
  }

  openKnown(id: string): Promise<boolean> {
    return this.#open(id, "open_workspace", { id });
  }

  /// Not in turn with the rest: a disk that does not answer would keep the
  /// user from choosing another folder. The last one asked for wins, here and
  /// in the backend.
  async #open(
    id: string | null,
    command: string,
    args: Record<string, unknown>,
  ): Promise<boolean> {
    const ticket = ++this.#openings;
    this.opening = { id };
    let state: FrontendState;
    try {
      await this.#lastTurn;
      state = await invokeLogged<FrontendState>(command, args);
    } catch (error) {
      if (ticket !== this.#openings) return false;
      throw error;
    } finally {
      if (ticket === this.#openings) this.opening = null;
    }
    if (ticket !== this.#openings) return false;

    this.#leaveFile();
    this.data = state;
    this.#preferences.showWelcome = false;
    const { locale } = this.#preferences;
    if (state.session_reset) {
      this.#notices.show(t(locale, "sessionPositionReset"), 6000);
    } else if (state.resume_from && state.total > 0) {
      this.resumeBanner = true;
    }

    if (state.subfolder_media_count && state.subfolder_media_count > 0) {
      this.#notices.show(
        format(
          locale,
          state.subfolder_media_count === 1 ? "subfolderMediaNoticeOne" : "subfolderMediaNotice",
          { count: state.subfolder_media_count },
        ),
        8000,
      );
    }
    this.focusRename();
    void this.#notices.refreshErrorLog();
    if (this.#missedJob) {
      this.#missedJob = false;
      void this.#replaceState("get_state");
    }
    // Opening a folder can repair what kept its jobs from being recorded.
    void this.#jobs.recordFinished();
    return true;
  }

  /// Saves and closes, and gives up on any folder that is still opening.
  /// False if it could not be saved: then it stays open.
  async close(): Promise<boolean> {
    if (this.actionInFlight) return false;
    this.#openings += 1;
    this.opening = null;
    if (!(await this.#replaceState("close_workspace"))) return false;
    this.#leaveFile();
    return true;
  }

  #leaveFile() {
    this.arrival.from = null;
    this.#left = [];
    this.gridOpen = false;
    this.resumeBanner = false;
    this.renameValue = "";
    this.#notices.trim = "";
  }

  async checkFfmpeg() {
    this.ffmpegAvailable = await invokeLogged<boolean>("check_ffmpeg");
  }

  openDialog = async () => {
    try {
      const folder = await invokeLogged<string | null>("pick_folder");
      if (folder) await this.open(folder);
    } catch (error) {
      this.#notices.fail(error);
    }
  };

  save = () =>
    this.#run(async () => {
      const { locale } = this.#preferences;
      const hasArmed = !!this.data.armed_folder;
      const hasName = !!this.renameValue.trim();

      if (!hasArmed && !hasName) {
        this.#notices.warn(t(locale, "writeName"));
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

  /// Renames, deletes or moves many files. `signature` is the one of the
  /// preview that the user has seen.
  async runBlock(request: BlockRequest, signature: string): Promise<boolean> {
    let done = false;
    const reviewed = this.data.item?.id;
    const typed = this.renameValue;
    await this.#run(async () => {
      try {
        done = await this.#act("run_block", { request, signature });
      } catch (error) {
        this.#notices.fail(error);
      }
    });
    // It is for the file under review, which was not one of these.
    if (this.data.item?.id === reviewed) this.renameValue = typed;
    return done;
  }

  /// Moves the file on screen without arming the folder.
  moveCurrent = (folder: string) =>
    this.#run(async () => {
      const { locale } = this.#preferences;
      if (this.renameValue.trim()) {
        this.#notices.warn(t(locale, "bulk.nameFirst"));
        return;
      }
      const trim = await this.#applyPendingTrim();
      if ((trim && !trim.success) || !this.data.item) return;
      const request: BlockRequest = {
        files: [this.data.item.id],
        action: { kind: "move", folder },
      };
      try {
        await this.#act("run_block", { request, signature: null }, trim, { focus: false });
      } catch (error) {
        this.#notices.fail(error);
      }
    });

  followBlock(progress: BlockProgress) {
    // The last one can arrive when it is already over.
    if (!this.actionInFlight) return;
    this.block = progress;
    // A large file can take minutes until there is more to say.
    this.#blockTimer ??= setTimeout(() => (this.blockShown = true), BLOCK_DELAY);
  }

  cancelBlock = () => {
    this.cancellingBlock = true;
    void invokeLogged("cancel_block");
  };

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
      this.#left.push(null);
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
    if (delta < 0 && this.data.current_index === 0) this.arrival.pulls += 1;
    this.arrival.from = delta > 0 ? "next" : "back";
    this.#skipsInFlight += 1;
    const moved = await this.#replaceState("skip_current", { delta });
    this.#skipsInFlight -= 1;
    if (!moved) return;
    this.renameValue = "";
    if (!this.data.session_complete) this.focusRename();
  }

  /// Puts that file on screen. False if it is no longer there.
  async goTo(path: string): Promise<boolean> {
    if (!this.idle || this.skipping) return false;
    const before = this.data.item?.id;
    this.#skipsInFlight += 1;
    const moved = await this.#replaceState("go_to_file", { path });
    this.#skipsInFlight -= 1;
    // What was being typed is for the file that was on screen.
    if (moved && this.data.item?.id !== before) {
      this.renameValue = "";
      this.#notices.trim = "";
    }
    return moved;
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

  /// Something other than an action changed the files. What is being edited in
  /// the options dialog stays.
  async refresh() {
    const { sort_mode, scan_recursive, rename_mode } = this.data;
    if (await this.#replaceState("get_state")) {
      Object.assign(this.data, { sort_mode, scan_recursive, rename_mode });
    }
  }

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
        const [openings, wasOpening] = [this.#openings, !!this.opening];
        const { state, notice } = await invokeLogged<FinalizedBatch>("finalize_batch_job", {
          jobId: job.job_id,
        });
        // Opening is out of turn, so either answer can be the newer one.
        if (this.opening) this.#missedJob = true;
        else if (wasOpening || openings !== this.#openings) void this.#replaceState("get_state");
        else this.data = state;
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
    this.#left.push(null);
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

  /// Whether it was done.
  #act(
    command: string,
    args?: Record<string, unknown>,
    trim?: ActionResult | null,
    options?: { focus: boolean },
  ): Promise<boolean> {
    return this.#inTurn(async () => {
      const result = await invokeLogged<ActionResult>(command, args);
      if (result.success) this.#arriveAfter(command);
      this.#applyResult(result, trim, options);
      return result.success;
    });
  }

  #arriveAfter(command: string) {
    if (command === "undo_last") {
      this.arrival.from = this.#left.pop() ?? null;
      return;
    }
    this.arrival.from = "next";
    this.#left.push(command === "trash_current" ? "below" : "above");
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

  /// One action at a time, and none while the next file is on its way: it
  /// would act on one the user has not seen.
  async #run(action: () => Promise<unknown>) {
    if (!this.idle || this.skipping) return;
    this.actionInFlight = true;
    try {
      await action();
    } finally {
      this.actionInFlight = false;
      this.block = null;
      this.blockShown = false;
      this.cancellingBlock = false;
      clearTimeout(this.#blockTimer);
      this.#blockTimer = undefined;
    }
  }

  /// `focus` is false when the user is not typing names.
  /// `trim` is the one that was applied just before, as part of saving.
  #applyResult(result: ActionResult, trim?: ActionResult | null, { focus = true } = {}) {
    const { locale } = this.#preferences;
    this.data = result.state;
    // It was about the file before this action.
    if (result.success) this.#notices.trim = "";
    let message =
      result.success && trim
        ? t(locale, "trim.savedWithRename")
        : translate(locale, result.message_key, result.message_args);
    let duration = 2200;

    // Keyed off what the action was, not off the wording it produced.
    if (result.success && ["action.trashed", "bulk.trashed", "bulk.trashedOne"].includes(result.message_key)) {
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

    if (result.success) this.#notices.show(message, duration);
    else this.#notices.problem(message);
    if (result.success) this.renameValue = "";
    if (focus) this.focusRename();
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

    this.#left.push(null);
    this.data = result.state;
    this.#reloadTrimmedVideo();
    return result;
  }

  #reloadTrimmedVideo() {
    this.video?.load();
    this.trimPanel?.resetAfterApply();
  }
}
