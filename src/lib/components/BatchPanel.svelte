<script lang="ts">
  import BatchProgress from "./BatchProgress.svelte";
  import BatchReplaceConfirmDialog from "./BatchReplaceConfirmDialog.svelte";
  import BatchSettingsForm from "./BatchSettingsForm.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import JobQueue from "./JobQueue.svelte";
  import MediaGrid from "./MediaGrid.svelte";
  import MediaToolbar from "./MediaToolbar.svelte";
  import Switch from "./Switch.svelte";
  import {
    applyRescan,
    backupFolders,
    builtInPresets,
    dedupeItems,
    defaultBatchSettings,
    estimateBatch,
    formatSize,
    isTauriAvailable,
    loadCapabilities,
    loadQueueItems,
    matchingPreset,
    pickFiles,
    sanitizeStoredSettings,
    scanFolder,
    shouldReseedQueue,
    selectedPaths,
  } from "../batch";
  import { invokeLogged } from "../errorReporter";
  import { format, t, type Locale } from "../i18n";
  import { ffmpegInstallCommand } from "../shortcuts";
  import type {
    BatchEstimate,
    BatchPreset,
    BatchSettings,
    FfmpegCapabilities,
    MediaItem,
  } from "../types";
  import type { Jobs } from "../state/jobs.svelte";
  import { MediaBrowser } from "../state/mediaBrowser.svelte";

  let {
    locale,
    jobs,
    open,
    hasQueue,
    queueFolder = null,
    initialItems = null,
    initialSettings = null,
    autoStart = false,
    demoStep = null,
    demoMode = false,
    onClose,
    onError,
  }: {
    locale: Locale;
    jobs: Jobs;
    open: boolean;
    hasQueue: boolean;
    /// The folder the open queue came from, so "Include subfolders" can
    /// re-scan it instead of only affecting folders added inside the panel.
    queueFolder?: string | null;
    /// Seeds the panel with one file (the "optimize this file" entry point).
    initialItems?: MediaItem[] | null;
    /// Settings chosen outside the panel, e.g. by the quick picker.
    initialSettings?: BatchSettings | null;
    /// Starts the job as soon as the panel opens ("Optimize now").
    autoStart?: boolean;
    /// Which step to show in screenshot mode.
    demoStep?: Step | null;
    demoMode?: boolean;
    onClose: () => void;
    onError: (message: string) => void;
  } = $props();

  type Step = "select" | "settings" | "run";

  let step = $state<Step>("select");
  /// The files to choose from, and the ones that take part.
  const browser = new MediaBrowser();
  browser.tileSize = 130;
  const items = $derived(browser.items);
  const selected = $derived(browser.selected);
  let settings = $state<BatchSettings>(defaultBatchSettings());
  let capabilities = $state<FfmpegCapabilities>({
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
  let savedPresets = $state<BatchPreset[]>([]);
  /// The job in the "run" step.
  let jobId = $state<string | null>(null);
  const job = $derived(jobs.find(jobId));
  /// There is more than the job on screen.
  const showQueue = $derived(jobs.pending.some((other) => other.job_id !== jobId));
  let cancelling = $state<Set<string>>(new Set());
  let busy = $state(false);
  let estimating = $state(false);
  let estimate = $state<BatchEstimate | null>(null);
  let estimateFor = $state("");
  let recursiveScan = $state(false);
  /// Folders added through "Add folder", so flipping "Include subfolders" can
  /// re-scan them. Without this the toggle only affected the *next* folder and
  /// looked completely dead on an already populated list.
  let scannedFolders = $state<string[]>([]);
  /// Which editor folder the current list came from, so reopening the panel
  /// after switching folders reseeds instead of showing the old queue.
  let seededQueueFolder = $state<string | null>(null);
  let showReplaceConfirm = $state(false);
  let showBackgroundCloseConfirm = $state(false);
  let initializationPromise: Promise<void> | null = null;
  let detectingEncoders = $state(false);
  let detection: Promise<void> = Promise.resolve();

  const presets = $derived([...builtInPresets(locale), ...savedPresets]);
  const activePreset = $derived(matchingPreset(presets, settings));
  const selectedItems = $derived(browser.selectedItems);
  const selectedBytes = $derived(
    selectedItems.reduce((sum, item) => sum + item.size_bytes, 0),
  );
  const hasVideos = $derived(selectedItems.some((item) => item.is_video));
  const hasImages = $derived(selectedItems.some((item) => !item.is_video));
  const hasHeic = $derived(
    selectedItems.some((item) => ["heic", "heif"].includes(item.extension)),
  );
  const replacesOriginals = $derived(settings.output.mode === "replace_original");
  /// Where the originals would go: next to each file, so one per folder.
  let backups = $state.raw<string[]>([]);
  const estimateFingerprint = $derived(
    JSON.stringify([selectedPaths(items, selected), settings]),
  );

  $effect(() => {
    if (!demoMode && estimate && estimateFor !== estimateFingerprint) {
      estimate = null;
    }
  });

  let wasOpen = $state(false);

  $effect(() => {
    if (open === wasOpen) return;
    wasOpen = open;
    if (!open) return;
    void openPanel();
  });

  /// Every file takes part until the user says otherwise.
  function useAll(files: MediaItem[]) {
    const unique = dedupeItems(files);
    browser.show(unique, { selected: new Set(unique.map((item) => item.id)) });
  }

  function selectOnly(matches: (item: MediaItem) => boolean) {
    browser.selected = new Set(items.filter(matches).map((item) => item.id));
  }

  async function openPanel() {
    if (demoMode) {
      if (initialItems) {
        useAll(initialItems);
      }
      jobId = jobs.list[0]?.job_id ?? null;
      if (demoStep === "settings") {
        estimate = {
          bytes_before: 1_224_802_304,
          estimated_bytes_after: 438_304_768,
          sampled_files: 8,
          total_files: 12,
          failed_samples: 0,
        };
      }
      step = demoStep ?? (jobId ? "run" : "select");
      return;
    }

    void detectEncoders(loadCapabilities);
    await ensureInitialized();
    await syncQueueSource();

    if (initialSettings) {
      settings = sanitizeStoredSettings(structuredClone($state.snapshot(initialSettings)));
    }

    // Reopening used to drop the user back wherever they left off, which read
    // as "it skipped the settings". Start at the beginning unless a job is
    // running, which is what they come to see, or a file was handed in.
    if (initialItems && initialItems.length > 0) {
      useAll(initialItems);
      step = "settings";
    } else if (jobs.running) {
      showPending();
    } else {
      step = "select";
      // Right after the start, those of the last run may not be here yet.
      void jobs.known.then(() => {
        if (open && step === "select" && jobs.running) showPending();
      });
    }

    if (autoStart && selected.size > 0) {
      await start();
    }
  }

  function goToStep(next: Step) {
    if (next === "settings" && selected.size === 0) return;
    if (next === "run" && !job) return;
    step = next;
  }

  async function initialize() {
    if (!isTauriAvailable()) {
      // Browser preview: show the panel but make it clear nothing can run.
      capabilities = { ...capabilities, available: false };
      return;
    }

    busy = true;
    try {
      savedPresets = await invokeLogged<BatchPreset[]>("get_batch_presets");
      const stored = await invokeLogged<BatchSettings | null>("get_last_batch_settings");
      if (stored) settings = sanitizeStoredSettings(stored);

    } catch (error) {
      onError(String(error));
    } finally {
      busy = false;
    }
  }

  /// Asks what this FFmpeg can do. The first answer for a build needs test
  /// encodes, so it is requested when the panel opens, never at startup, and
  /// the panel stays usable meanwhile.
  function detectEncoders(load: () => Promise<FfmpegCapabilities>): Promise<void> {
    if (!isTauriAvailable() || detectingEncoders) return detection;
    detectingEncoders = true;
    detection = load()
      .then((detected) => {
        capabilities = detected;
      })
      .catch((error) => onError(String(error)))
      .finally(() => {
        detectingEncoders = false;
      });
    return detection;
  }

  function redetectEncoders() {
    void detectEncoders(() =>
      invokeLogged<FfmpegCapabilities>("redetect_ffmpeg_capabilities"),
    );
  }

  /// Seeds the panel from the folder the editor has open, every time it is
  /// opened. `initialize()` runs once and is memoized, so it cannot do this:
  /// a folder opened after the app started would never reach the panel.
  /// Folders and files the user added in the panel survive reopening, unless
  /// the editor has moved to a different folder since.
  function showPending() {
    const active = jobs.pending.find((other) => !other.waiting_for);
    jobId = (active ?? jobs.pending[0]).job_id;
    step = "run";
  }

  async function syncQueueSource() {
    const reseed = shouldReseedQueue({
      hasQueue,
      hasInitialItems: !!initialItems && initialItems.length > 0,
      itemCount: items.length,
      seededFolder: seededQueueFolder,
      queueFolder: queueFolder ?? null,
    });
    if (!reseed) return;

    busy = true;
    try {
      useAll(await loadQueueItems());
      // The queue is a folder scan too, so "Include subfolders" and "Change
      // folder" both have something to act on.
      scannedFolders = queueFolder ? [queueFolder] : [];
      seededQueueFolder = queueFolder ?? null;
    } catch (error) {
      onError(String(error));
    } finally {
      busy = false;
    }
  }

  function ensureInitialized(): Promise<void> {
    if (!initializationPromise) {
      initializationPromise = initialize();
    }
    return initializationPromise;
  }

  async function addFiles() {
    busy = true;
    try {
      const added = await pickFiles();
      mergeItems(added);
    } catch (error) {
      onError(String(error));
    } finally {
      busy = false;
    }
  }

  /// The output must never feed itself: whatever the last run produced would
  /// otherwise be queued and re-encoded. A custom folder is one absolute path;
  /// the per-file subfolder mode can only be matched by name.
  function scanExcludes(): { dirs: string[]; names: string[] } {
    if (settings.output.mode === "custom_folder" && settings.output.path) {
      return { dirs: [settings.output.path], names: [] };
    }
    if (settings.output.mode === "subfolder" && settings.output.name) {
      return { dirs: [], names: [settings.output.name] };
    }
    return { dirs: [], names: [] };
  }

  async function addFolder() {
    busy = true;
    try {
      const folder = await invokeLogged<string | null>("pick_folder");
      if (!folder) return;
      const excludes = scanExcludes();
      const added = await scanFolder(folder, recursiveScan, excludes.dirs, excludes.names);
      if (added.length === 0) {
        onError(t(locale, "batch.select.folderEmpty"));
        return;
      }
      if (!scannedFolders.includes(folder)) scannedFolders = [...scannedFolders, folder];
      mergeItems(added);
    } catch (error) {
      onError(String(error));
    } finally {
      busy = false;
    }
  }

  /// Replaces the source folder instead of adding to it. The panel opens on
  /// the folder the editor has open, so the common move is swapping it, not
  /// stacking a second one: `applyRescan` drops what the previous folders
  /// contributed and keeps files that were added one by one.
  async function changeFolder() {
    busy = true;
    try {
      const folder = await invokeLogged<string | null>("pick_folder");
      if (!folder) return;
      const excludes = scanExcludes();
      const scanned = await scanFolder(folder, recursiveScan, excludes.dirs, excludes.names);
      if (scanned.length === 0) {
        onError(t(locale, "batch.select.folderEmpty"));
        return;
      }
      const rebuilt = applyRescan(items, scannedFolders, scanned, selected);
      scannedFolders = [folder];
      browser.show(rebuilt.items, { selected: rebuilt.selected });
    } catch (error) {
      onError(String(error));
    } finally {
      busy = false;
    }
  }

  /// Re-runs every folder scan with the new recursion setting. Items that were
  /// not produced by a folder scan (the open queue, individually picked files)
  /// survive untouched, and so does the current selection for items that the
  /// re-scan still returns.
  async function applyRecursiveScan(next: boolean) {
    recursiveScan = next;
    if (scannedFolders.length === 0) return;

    busy = true;
    try {
      const excludes = scanExcludes();
      const rescanned: MediaItem[] = [];
      for (const folder of scannedFolders) {
        rescanned.push(
          ...(await scanFolder(folder, next, excludes.dirs, excludes.names)),
        );
      }

      const rebuilt = applyRescan(items, scannedFolders, rescanned, selected);
      browser.show(rebuilt.items, { selected: rebuilt.selected });
    } catch (error) {
      onError(String(error));
    } finally {
      busy = false;
    }
  }

  function mergeItems(added: MediaItem[]) {
    const merged = dedupeItems([...items, ...added]);
    browser.show(merged, {
      selected: new Set([...selected, ...added.map((item) => item.id)]),
    });
  }

  async function pickOutputFolder() {
    try {
      const folder = await invokeLogged<string | null>("pick_folder");
      if (!folder) return;
      settings.output = { mode: "custom_folder", path: folder };
    } catch (error) {
      onError(String(error));
    }
  }

  function applyPreset(preset: BatchPreset) {
    // $state.snapshot first: structuredClone throws on a reactive proxy, which
    // is why clicking a saved preset used to do nothing at all.
    // Output mode is part of the preset, but a destructive one never survives
    // a load: it has to go through the confirmation dialog again.
    settings = sanitizeStoredSettings(structuredClone($state.snapshot(preset.settings)));
  }

  async function savePreset(name: string) {
    try {
      savedPresets = await invokeLogged<BatchPreset[]>("save_batch_preset", {
        preset: {
          id: `user-${Date.now()}`,
          name,
          settings: sanitizeStoredSettings(structuredClone($state.snapshot(settings))),
        },
      });
    } catch (error) {
      onError(String(error));
    }
  }

  async function deletePreset(id: string) {
    try {
      savedPresets = await invokeLogged<BatchPreset[]>("delete_batch_preset", { id });
    } catch (error) {
      onError(String(error));
    }
  }

  async function requestReplaceMode() {
    try {
      backups = await backupFolders("convert", selectedPaths(items, selected));
      showReplaceConfirm = true;
    } catch (error) {
      onError(String(error));
    }
  }

  function confirmReplaceMode() {
    settings.output = { mode: "replace_original", backup: true, confirmed: true };
    showReplaceConfirm = false;
  }

  function cancelReplaceMode() {
    showReplaceConfirm = false;
    if (settings.output.mode === "replace_original") {
      settings.output = { mode: "subfolder", name: "_optimized" };
    }
  }

  async function start() {
    const paths = selectedPaths(items, selected);
    if (paths.length === 0) {
      onError(t(locale, "batch.run.noSelection"));
      return;
    }
    // "Optimize now" gets here before the answer does.
    await detection;
    if (!capabilities.available) {
      onError(format(locale, "batch.ffmpegMissing", { command: ffmpegInstallCommand() }));
      return;
    }
    if (hasHeic && !capabilities.heic_decode) {
      onError(t(locale, "batch.heicWarning"));
      return;
    }

    busy = true;
    try {
      jobId = (await jobs.start(paths, $state.snapshot(settings))).job_id;
      step = "run";
    } catch (error) {
      // Some are message keys.
      onError(t(locale, String(error)));
    } finally {
      busy = false;
    }
  }

  async function estimateSize() {
    const paths = selectedPaths(items, selected);
    if (paths.length === 0 || demoMode) return;
    estimating = true;
    const fingerprint = estimateFingerprint;
    try {
      const result = await estimateBatch(paths, $state.snapshot(settings));
      if (fingerprint === estimateFingerprint) {
        estimate = result;
        estimateFor = fingerprint;
      }
    } catch (error) {
      onError(String(error));
    } finally {
      estimating = false;
    }
  }

  async function cancel(id: string) {
    cancelling = new Set([...cancelling, id]);
    try {
      await jobs.cancel(id);
    } catch (error) {
      cancelling = new Set([...cancelling].filter((other) => other !== id));
      onError(t(locale, String(error)));
    }
  }

  async function retry(id: string) {
    try {
      await jobs.retry(id);
    } catch (error) {
      onError(t(locale, String(error)));
    }
  }

  function requestClose() {
    if (jobs.running) {
      showBackgroundCloseConfirm = true;
      return;
    }
    onClose();
  }

  function closeInBackground() {
    showBackgroundCloseConfirm = false;
    onClose();
  }

  function handleKeydown(event: KeyboardEvent) {
    if (event.key === "Escape" && !showReplaceConfirm && !showBackgroundCloseConfirm) {
      event.preventDefault();
      requestClose();
    }
  }
</script>

<svelte:window onkeydown={open ? handleKeydown : undefined} />

{#if open}
  <div class="modal-backdrop batch-backdrop">
    <button
      type="button"
      class="modal-scrim"
      aria-label={t(locale, "common.close")}
      onclick={requestClose}
    ></button>
    <div
      class="modal-card batch-card"
      role="dialog"
      aria-modal="true"
      aria-labelledby="batch-title"
      tabindex="-1"
    >
      <header class="batch-header">
        <div>
          <h2 id="batch-title">{t(locale, "batch.title")}</h2>
          <p class="batch-subtitle">{t(locale, "batch.subtitle")}</p>
        </div>
        <div class="batch-steps">
          <button
            type="button"
            class:active={step === "select"}
            onclick={() => goToStep("select")}
          >
            {t(locale, "batch.stepSelect")}
          </button>
          <button
            type="button"
            class:active={step === "settings"}
            disabled={selected.size === 0}
            onclick={() => goToStep("settings")}
          >
            {t(locale, "batch.stepSettings")}
          </button>
          <button
            type="button"
            class:active={step === "run"}
            disabled={!job}
            onclick={() => goToStep("run")}
          >
            {t(locale, "batch.stepRun")}
          </button>
        </div>
      </header>

      {#if !capabilities.available}
        <p class="batch-warning">
          {format(locale, "batch.ffmpegMissing", { command: ffmpegInstallCommand() })}
        </p>
      {:else if hasHeic && !capabilities.heic_decode}
        <p class="batch-warning">{t(locale, "batch.heicWarning")}</p>
      {/if}

      <div class="batch-body">
        {#if step === "select"}
          <div class="batch-source-folder">
            <span class="batch-source-label">{t(locale, "batch.select.sourceFolder")}</span>
            {#if scannedFolders.length > 0}
              <span class="batch-source-path" title={scannedFolders.join("\n")}>
                {scannedFolders[0]}
              </span>
              {#if scannedFolders.length > 1}
                <span class="batch-source-extra">
                  {format(locale, "batch.select.sourceFolderExtra", {
                    count: scannedFolders.length - 1,
                  })}
                </span>
              {/if}
            {:else}
              <span class="batch-source-path empty">
                {t(locale, "batch.select.sourceFolderNone")}
              </span>
            {/if}
            <button type="button" class="ghost-btn" disabled={busy} onclick={changeFolder}>
              {t(
                locale,
                scannedFolders.length > 0
                  ? "batch.select.changeFolder"
                  : "batch.select.chooseFolder",
              )}
            </button>
          </div>
          <div class="batch-sources">
            <button type="button" class="ghost-btn" disabled={busy} onclick={addFolder}>
              {t(locale, "batch.select.addFolder")}
            </button>
            <button type="button" class="ghost-btn" disabled={busy} onclick={addFiles}>
              {t(locale, "batch.select.addFiles")}
            </button>
            <Switch
              checked={recursiveScan}
              disabled={busy}
              label={t(locale, "batch.select.includeSubfolders")}
              hint={t(locale, "batch.select.includeSubfoldersHint")}
              onchange={(next) => void applyRecursiveScan(next)}
            />
          </div>
          {#if items.length === 0}
            <p class="batch-empty">{t(locale, "batch.select.empty")}</p>
          {:else}
            <div class="batch-select">
              <MediaToolbar {locale} {browser} />
              <div class="batch-select-toolbar">
                <button
                  type="button"
                  class="ghost-btn"
                  disabled={busy}
                  onclick={() => browser.selectShown()}
                >
                  {t(locale, "batch.select.all")}
                </button>
                <button
                  type="button"
                  class="ghost-btn"
                  disabled={busy}
                  onclick={() => browser.clearSelection()}
                >
                  {t(locale, "batch.select.none")}
                </button>
                <button
                  type="button"
                  class="ghost-btn"
                  disabled={busy}
                  onclick={() => selectOnly((item) => item.is_video)}
                >
                  {t(locale, "batch.select.onlyVideos")}
                </button>
                <button
                  type="button"
                  class="ghost-btn"
                  disabled={busy}
                  onclick={() => selectOnly((item) => !item.is_video)}
                >
                  {t(locale, "batch.select.onlyImages")}
                </button>
                <span class="batch-select-count">
                  {format(locale, "batch.select.selected", {
                    count: selectedItems.length,
                    size: formatSize(selectedBytes),
                  })}
                  {#if browser.selectedOutOfSight > 0}
                    {format(locale, "grid.outOfSight", { count: browser.selectedOutOfSight })}
                  {/if}
                </span>
              </div>
              {#if browser.shown.length === 0}
                <p class="batch-empty">{t(locale, "grid.noMatches")}</p>
              {:else}
                <MediaGrid {locale} {browser} toggling disabled={busy} {demoMode} />
              {/if}
            </div>
          {/if}
        {:else if step === "settings"}
          <BatchSettingsForm
            {locale}
            bind:settings
            {capabilities}
            {hasVideos}
            {hasImages}
            {presets}
            activePresetId={activePreset?.id ?? null}
            onSavePreset={(name) => void savePreset(name)}
            onDeletePreset={(id) => void deletePreset(id)}
            onApplyPreset={applyPreset}
            onPickOutputFolder={() => void pickOutputFolder()}
            onRequestReplaceMode={() => void requestReplaceMode()}
          />
          {#if hasVideos || !capabilities.available}
            <div class="encoder-detection">
              <span role="status">
                {t(
                  locale,
                  detectingEncoders
                    ? "batch.settings.hardwareDetecting"
                    : "batch.settings.hardwareDetectHint",
                )}
              </span>
              <button
                type="button"
                class="ghost-btn"
                disabled={detectingEncoders || demoMode}
                onclick={redetectEncoders}
              >
                {t(locale, "batch.settings.hardwareDetect")}
              </button>
            </div>
          {/if}
          {#if estimate}
            <div class="batch-estimate" aria-live="polite">
              <strong>{t(locale, "batch.estimate.title")}</strong>
              <span>
                {formatSize(estimate.bytes_before)} → {formatSize(estimate.estimated_bytes_after)}
                ({format(locale, "batch.estimate.samples", {
                  sampled: estimate.sampled_files,
                  total: estimate.total_files,
                })})
              </span>
              {#if estimate.failed_samples > 0}
                <small>
                  {format(locale, "batch.estimate.failed", { count: estimate.failed_samples })}
                </small>
              {/if}
            </div>
          {/if}
        {:else if job}
          {#if showQueue}
            <JobQueue
              {locale}
              jobs={jobs.pending}
              current={jobId}
              {cancelling}
              onSelect={(id) => (jobId = id)}
              onCancel={(id) => void cancel(id)}
              onRetry={(id) => void retry(id)}
            />
          {/if}
          <BatchProgress
            {locale}
            {job}
            cancelling={cancelling.has(job.job_id)}
            onCancel={showQueue ? undefined : () => void cancel(job.job_id)}
            onRetry={showQueue ? undefined : () => void retry(job.job_id)}
            {onError}
          />
        {/if}
      </div>

      <div class="modal-actions batch-actions">
        {#if step === "settings"}
          <button type="button" class="ghost-btn" onclick={() => (step = "select")}>
            {t(locale, "batch.back")}
          </button>
        {/if}

        {#if step === "select"}
          <button
            type="button"
            class="primary-btn"
            disabled={selected.size === 0 || busy}
            onclick={() => (step = "settings")}
          >
            {t(locale, "batch.next")}
          </button>
        {:else if step === "settings"}
          <button
            type="button"
            class="ghost-btn"
            disabled={busy || estimating || selected.size === 0 || demoMode}
            onclick={() => void estimateSize()}
          >
            {estimating ? t(locale, "batch.estimate.running") : t(locale, "batch.estimate.action")}
          </button>
          <button
            type="button"
            class={replacesOriginals ? "danger-btn" : "primary-btn"}
            disabled={
              busy ||
              detectingEncoders ||
              selected.size === 0 ||
              !capabilities.available ||
              (hasHeic && !capabilities.heic_decode)
            }
            onclick={() => void start()}
          >
            {format(locale, replacesOriginals ? "batch.run.startReplace" : "batch.run.start", {
              count: selectedItems.length,
            })}
          </button>
        {:else}
          <button type="button" class="ghost-btn" onclick={() => (step = "select")}>
            {t(locale, job?.running ? "batch.run.addAnother" : "batch.back")}
          </button>
        {/if}

        <button type="button" class="ghost-btn" onclick={requestClose}>
          {t(locale, "batch.close")}
        </button>
      </div>

      {#if step === "settings" && selected.size > 0}
        <p class="batch-footnote">
          {format(locale, "batch.select.selected", {
            count: selectedItems.length,
            size: formatSize(selectedBytes),
          })}
        </p>
      {/if}
    </div>
  </div>
{/if}

<BatchReplaceConfirmDialog
  {locale}
  open={showReplaceConfirm}
  fileCount={selectedItems.length}
  totalBytes={selectedBytes}
  backupFolders={backups}
  onConfirm={confirmReplaceMode}
  onCancel={cancelReplaceMode}
/>

<ConfirmDialog
  {locale}
  open={showBackgroundCloseConfirm}
  message={t(locale, "batch.run.closeWarning")}
  confirmLabel={t(locale, "batch.run.closeAnyway")}
  onConfirm={closeInBackground}
  onCancel={() => (showBackgroundCloseConfirm = false)}
/>

<style>
  .encoder-detection {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    margin-top: 14px;
    font-size: 12px;
  }

  .encoder-detection span {
    opacity: 0.72;
  }

  .encoder-detection button {
    flex-shrink: 0;
  }
</style>
