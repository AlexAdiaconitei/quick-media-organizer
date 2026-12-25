import { tick } from "svelte";

import {
  applyRescan,
  backupFolders,
  builtInPresets,
  dedupeItems,
  defaultBatchSettings,
  estimateBatch,
  isTauriAvailable,
  loadCapabilities,
  loadQueueItems,
  matchingPreset,
  pickFiles,
  sanitizeStoredSettings,
  scanFolder,
  selectedPaths,
  shouldReseedQueue,
} from "../batch";
import { invokeLogged } from "../errorReporter";
import { format, t } from "../i18n";
import { ffmpegInstallCommand } from "../shortcuts";
import type {
  BatchEstimate,
  BatchPreset,
  BatchSettings,
  FfmpegCapabilities,
  MediaItem,
} from "../types";
import type { Jobs } from "./jobs.svelte";
import { MediaBrowser } from "./mediaBrowser.svelte";
import type { Notices } from "./notices.svelte";
import type { Preferences } from "./preferences.svelte";
import type { Workspace } from "./workspace.svelte";

/// The files whose originals would be replaced, and where those would go.
interface ReplaceQuestion {
  paths: readonly string[];
  count: number;
  bytes: number;
  folders: string[];
  /// The open folder, the only one where they could be undone.
  undoIn: string | null;
  /// The user had already pressed the button to start.
  starting: boolean;
}

const isHeic = ({ extension }: MediaItem) => ["heic", "heif"].includes(extension);

/// Choosing many files and how to convert them. It keeps everything while the
/// user is somewhere else; what was started goes on in `Jobs`.
export class Batch {
  /// It is the view on screen, over the one it was opened from.
  open = $state(false);
  /// The files to choose from, and the ones that take part.
  readonly browser = new MediaBrowser();
  settings = $state<BatchSettings>(defaultBatchSettings());
  capabilities = $state.raw<FfmpegCapabilities>({
    available: true,
    h264: true,
    h265: true,
    av1: false,
    webp: true,
    avif: false,
    heic_decode: true,
    version: null,
    video_backends: [],
  });
  savedPresets = $state.raw<BatchPreset[]>([]);
  /// Files are being looked for, or a job is being added.
  busy = $state(false);
  estimating = $state(false);
  recursive = $state(false);
  detecting = $state(false);
  /// Folders whose files are on the list, to look in them again.
  folders = $state.raw<string[]>([]);
  /// While the user is asked about replacing the originals.
  replacing = $state.raw<ReplaceQuestion | null>(null);
  root = $state.raw<HTMLElement | null>(null);

  readonly selectedItems = $derived(this.browser.selectedItems);
  readonly paths = $derived(selectedPaths(this.browser.items, this.browser.selected));
  readonly bytes = $derived(this.selectedItems.reduce((sum, item) => sum + item.size_bytes, 0));
  readonly hasVideos = $derived(this.selectedItems.some((item) => item.is_video));
  readonly hasImages = $derived(this.selectedItems.some((item) => !item.is_video));
  readonly unreadableHeic = $derived(
    !this.capabilities.heic_decode && this.selectedItems.some(isHeic),
  );
  readonly replaces = $derived(this.settings.output.mode === "replace_original");
  readonly presets: BatchPreset[] = $derived.by(() => [
    ...builtInPresets(this.#preferences.locale),
    ...this.savedPresets,
  ]);
  readonly presetId = $derived(matchingPreset(this.presets, this.settings)?.id ?? null);
  readonly canStart = $derived(
    !this.busy &&
      !this.detecting &&
      this.paths.length > 0 &&
      this.capabilities.available &&
      !this.unreadableHeic,
  );

  /// What the estimate below was made for.
  #estimated = $state.raw<{ of: string; estimate: BatchEstimate } | null>(null);
  readonly #choice = $derived(JSON.stringify([this.paths, this.settings]));
  /// Null when there is none for what is chosen now.
  readonly estimate = $derived(
    this.#estimated?.of === this.#choice ? this.#estimated.estimate : null,
  );

  #workspace: Workspace;
  #jobs: Jobs;
  #preferences: Preferences;
  #notices: Notices;
  #detection: Promise<void> = Promise.resolve();
  #loading: Promise<void> | null = null;
  /// The folder of the workspace that the list came from. Null when its files
  /// were handed in.
  #seededFolder: string | null = null;
  /// What the user agreed to replace, and nothing else.
  #agreed: Pick<ReplaceQuestion, "paths" | "undoIn"> = { paths: [], undoIn: null };

  constructor(workspace: Workspace, jobs: Jobs, preferences: Preferences, notices: Notices) {
    this.#workspace = workspace;
    this.#jobs = jobs;
    this.#preferences = preferences;
    this.#notices = notices;
    this.browser.tileSize = 130;
  }

  /// With the files of the open folder, or only `items`.
  async show(items: readonly MediaItem[] = [], settings?: BatchSettings) {
    this.open = true;
    void this.#detect(loadCapabilities);
    if (items.length > 0) {
      this.use(items);
      this.#seededFolder = null;
      this.folders = [];
    }
    await this.#load();
    // Not before: loading brings the settings of the last time.
    if (settings) this.settings = sanitizeStoredSettings(structuredClone($state.snapshot(settings)));
    if (items.length === 0) await this.#seed();
  }

  close() {
    this.open = false;
  }

  /// Every file takes part until the user says otherwise.
  use(items: readonly MediaItem[]) {
    const unique = dedupeItems([...items]);
    this.browser.show(unique, { selected: new Set(unique.map((item) => item.id)) });
  }

  /// What the user chose the last time. Only once.
  #load(): Promise<void> {
    this.#loading ??= this.#busyWhile(async () => {
      if (!isTauriAvailable()) {
        // Browser preview: make it clear that nothing can run.
        this.capabilities = { ...this.capabilities, available: false };
        return;
      }
      this.savedPresets = await invokeLogged<BatchPreset[]>("get_batch_presets");
      const stored = await invokeLogged<BatchSettings | null>("get_last_batch_settings");
      if (stored) this.settings = sanitizeStoredSettings(stored);
    });
    return this.#loading;
  }

  /// The list follows the open folder, but what the user added here stays
  /// until there is another one.
  async #seed() {
    const { folder_path, total } = this.#workspace.data;
    const queueFolder = folder_path ?? null;
    const isOld = shouldReseedQueue({
      hasQueue: !!folder_path && total > 0,
      hasInitialItems: false,
      itemCount: this.browser.items.length,
      seededFolder: this.#seededFolder,
      queueFolder,
    });
    if (!isOld) return;
    await this.#busyWhile(async () => {
      this.use(await loadQueueItems());
      this.folders = queueFolder ? [queueFolder] : [];
      this.#seededFolder = queueFolder;
    });
  }

  async #busyWhile(work: () => Promise<void>) {
    this.busy = true;
    try {
      await work();
    } catch (error) {
      this.#notices.fail(error);
    } finally {
      this.busy = false;
    }
  }

  /// Asks what this FFmpeg can do. The first answer for a build needs test
  /// encodes, so nothing waits for it until something is started.
  #detect(load: () => Promise<FfmpegCapabilities>): Promise<void> {
    if (!isTauriAvailable() || this.detecting) return this.#detection;
    this.detecting = true;
    this.#detection = load()
      .then((detected) => void (this.capabilities = detected))
      .catch((error) => this.#notices.fail(error))
      .finally(() => (this.detecting = false));
    return this.#detection;
  }

  detectAgain = () => {
    void this.#detect(() => invokeLogged<FfmpegCapabilities>("redetect_ffmpeg_capabilities"));
  };

  /// What a job makes must never be converted again. A folder of the user is
  /// one path; the one next to each file can only be told by its name.
  #scan(folder: string): Promise<MediaItem[]> {
    const { output } = this.settings;
    const dirs = output.mode === "custom_folder" && output.path ? [output.path] : [];
    const names = output.mode === "subfolder" && output.name ? [output.name] : [];
    return scanFolder(folder, this.recursive, dirs, names);
  }

  async #pickFolder(): Promise<{ folder: string; found: MediaItem[] } | null> {
    const folder = await invokeLogged<string | null>("pick_folder");
    if (!folder) return null;
    const found = await this.#scan(folder);
    if (found.length > 0) return { folder, found };
    this.#notices.warn(t(this.#preferences.locale, "batch.select.folderEmpty"));
    return null;
  }

  #add(items: MediaItem[]) {
    this.browser.show(dedupeItems([...this.browser.items, ...items]), {
      selected: new Set([...this.browser.selected, ...items.map((item) => item.id)]),
    });
  }

  addFiles = () => this.#busyWhile(async () => this.#add(await pickFiles()));

  addFolder = () =>
    this.#busyWhile(async () => {
      const picked = await this.#pickFolder();
      if (!picked) return;
      this.folders = [...new Set([...this.folders, picked.folder])];
      this.#add(picked.found);
    });

  /// Another folder instead of the ones there are. Files that were added one
  /// by one stay.
  changeFolder = () =>
    this.#busyWhile(async () => {
      const picked = await this.#pickFolder();
      if (!picked) return;
      this.#replaceScanned(picked.found);
      this.folders = [picked.folder];
    });

  setRecursive = (recursive: boolean) => {
    this.recursive = recursive;
    if (this.folders.length === 0) return;
    void this.#busyWhile(async () => {
      const found = [];
      for (const folder of this.folders) found.push(...(await this.#scan(folder)));
      this.#replaceScanned(found);
    });
  };

  #replaceScanned(found: MediaItem[]) {
    const { items, selected } = this.browser;
    const rebuilt = applyRescan(items, this.folders, found, selected);
    this.browser.show(rebuilt.items, { selected: rebuilt.selected });
  }

  selectOnly(matches: (item: MediaItem) => boolean) {
    const matching = this.browser.items.filter(matches);
    this.browser.selected = new Set(matching.map((item) => item.id));
  }

  pickOutputFolder = async () => {
    try {
      const path = await invokeLogged<string | null>("pick_folder");
      if (path) this.settings.output = { mode: "custom_folder", path };
    } catch (error) {
      this.#notices.fail(error);
    }
  };

  /// Replacing the originals is never part of a preset: it is asked each time.
  applyPreset = ({ settings }: BatchPreset) => {
    this.settings = sanitizeStoredSettings(structuredClone($state.snapshot(settings)));
  };

  savePreset = (name: string) => {
    const settings = sanitizeStoredSettings(structuredClone($state.snapshot(this.settings)));
    const preset = { id: `user-${Date.now()}`, name, settings };
    return this.#changePresets("save_batch_preset", { preset });
  };

  deletePreset = (id: string) => this.#changePresets("delete_batch_preset", { id });

  async #changePresets(command: string, args: Record<string, unknown>) {
    try {
      this.savedPresets = await invokeLogged<BatchPreset[]>(command, args);
    } catch (error) {
      this.#notices.fail(error);
    }
  }

  askToReplace = () => this.#askToReplace(false);

  async #askToReplace(starting: boolean) {
    const { paths, bytes } = this;
    const count = this.selectedItems.length;
    const undoIn = this.#workspace.data.folder_path ?? null;
    try {
      const folders = await backupFolders("convert", paths);
      this.replacing = { paths, count, bytes, folders, undoIn, starting };
    } catch (error) {
      this.#notices.fail(error);
    }
  }

  /// More files may have been chosen since the user was asked, or the folder
  /// closed. Fewer files are fine.
  #isAgreed(): boolean {
    const agreed = new Set(this.#agreed.paths);
    const undoIn = this.#workspace.data.folder_path ?? null;
    return undoIn === this.#agreed.undoIn && this.paths.every((path) => agreed.has(path));
  }

  confirmReplacing = async () => {
    if (!this.replacing) return;
    const { starting } = this.replacing;
    this.#agreed = this.replacing;
    this.settings.output = { mode: "replace_original", backup: true, confirmed: true };
    this.replacing = null;
    if (starting) await this.start();
  };

  keepOriginals = () => {
    this.replacing = null;
    this.#agreed = { paths: [], undoIn: null };
    if (this.replaces) this.settings.output = { mode: "subfolder", name: "_optimized" };
  };

  estimateSize = async () => {
    const of = this.#choice;
    this.estimating = true;
    try {
      const estimate = await estimateBatch(this.paths, $state.snapshot(this.settings));
      this.#estimated = { of, estimate };
    } catch (error) {
      this.#notices.fail(error);
    } finally {
      this.estimating = false;
    }
  };

  /// Screenshot mode only.
  showEstimate(estimate: BatchEstimate) {
    this.#estimated = { of: this.#choice, estimate };
  }

  /// Adds what is chosen to the queue, and leaves the list ready for more.
  start = async () => {
    if (!this.canStart) return;
    if (this.replaces && !this.#isAgreed()) {
      await this.#askToReplace(true);
      return;
    }
    await this.#busyWhile(async () => {
      await this.#jobs.start(this.paths, $state.snapshot(this.settings));
      this.browser.clearSelection();
      // The question was about those files.
      this.keepOriginals();
    });
    await tick();
    // The button that was pressed can no longer be used.
    if (document.activeElement === document.body) this.browser.root?.focus({ preventScroll: true });
  };

  /// One file, with the settings of the side panel, without going anywhere.
  optimizeNow = async (item: MediaItem | null | undefined) => {
    if (!item || this.busy) return;
    const { locale } = this.#preferences;
    await this.#busyWhile(async () => {
      await this.#detect(loadCapabilities);
      const { available, heic_decode } = this.capabilities;
      if (!available) {
        const command = ffmpegInstallCommand();
        this.#notices.problem(format(locale, "batch.ffmpegMissing", { command }));
      } else if (!heic_decode && isHeic(item)) {
        this.#notices.problem(t(locale, "batch.heicWarning"));
      } else {
        await this.#jobs.start(item.paths, $state.snapshot(this.#jobs.quickSettings));
        this.#notices.show(t(locale, "batch.run.addedOne"), 4000);
      }
    });
  };
}
