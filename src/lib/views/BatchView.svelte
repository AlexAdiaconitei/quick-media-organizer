<script lang="ts">
  import { formatSize } from "../batch";
  import BatchReplaceConfirmDialog from "../components/BatchReplaceConfirmDialog.svelte";
  import BatchSettingsForm from "../components/BatchSettingsForm.svelte";
  import EmptyState from "../components/EmptyState.svelte";
  import Icon from "../components/Icon.svelte";
  import JobList from "../components/JobList.svelte";
  import MediaGrid from "../components/MediaGrid.svelte";
  import MediaToolbar from "../components/MediaToolbar.svelte";
  import Switch from "../components/Switch.svelte";
  import type { IconName } from "../components/icons";
  import { format, t } from "../i18n";
  import { ffmpegInstallCommand } from "../shortcuts";
  import { getApp } from "../state/app.svelte";
  import type { MediaItem } from "../types";

  const app = getApp();
  const { batch, jobs, preferences } = app;
  const { browser } = batch;

  const locale = $derived(preferences.locale);
  const demoMode = !!app.screenshotMode;

  const quickChoices: { label: string; icon: IconName; run: () => void }[] = [
    { label: "batch.select.all", icon: "selectAll", run: () => browser.selectShown() },
    { label: "batch.select.none", icon: "selectNone", run: () => browser.clearSelection() },
    { label: "batch.select.onlyVideos", icon: "video", run: () => batch.selectOnly((item) => item.is_video) },
    {
      label: "batch.select.onlyImages",
      icon: "photo",
      run: () => batch.selectOnly((item: MediaItem) => !item.is_video),
    },
  ];
</script>

<main
  class="batch-view"
  aria-label={t(locale, "batch.title")}
  tabindex="-1"
  bind:this={batch.root}
>
  {#if !batch.capabilities.available}
    <p class="problem" role="alert">
      {format(locale, "batch.ffmpegMissing", { command: ffmpegInstallCommand() })}
    </p>
  {:else if batch.unreadableHeic}
    <p class="problem" role="alert">{t(locale, "batch.heicWarning")}</p>
  {/if}

  <section class="files" aria-label={t(locale, "batch.files")}>
    <div class="source">
      <Icon name="folder" />
      {#if batch.folders.length > 0}
        <span class="path" title={batch.folders.join("\n")}><bdi>{batch.folders[0]}</bdi></span>
        {#if batch.folders.length > 1}
          <span class="extra">
            {format(locale, "batch.select.sourceFolderExtra", { count: batch.folders.length - 1 })}
          </span>
        {/if}
      {:else}
        <span class="path none">{t(locale, "batch.select.sourceFolderNone")}</span>
      {/if}
      {#if batch.folders.length > 0}
        <button type="button" class="ghost-btn small" disabled={batch.busy} onclick={batch.changeFolder}>
          <Icon name="folderOpen" size={16} />
          {t(locale, "batch.select.changeFolder")}
        </button>
      {/if}
      <button type="button" class="ghost-btn small" disabled={batch.busy} onclick={batch.addFolder}>
        <Icon name="folderPlus" size={16} />
        {t(locale, "batch.select.addFolder")}
      </button>
      <button type="button" class="ghost-btn small" disabled={batch.busy} onclick={batch.addFiles}>
        <Icon name="plus" size={16} />
        {t(locale, "batch.select.addFiles")}
      </button>
    </div>

    {#if browser.items.length > 0}
      <div class="tools"><MediaToolbar {locale} {browser} /></div>
      <div class="choose">
        {#each quickChoices as { label, icon, run } (label)}
          <button type="button" class="ghost-btn small" disabled={batch.busy} onclick={run}>
            <Icon name={icon} size={16} />
            {t(locale, label)}
          </button>
        {/each}
        <div class="recursive" title={t(locale, "batch.select.includeSubfoldersHint")}>
          <Switch
            checked={batch.recursive}
            disabled={batch.busy || batch.folders.length === 0}
            label={t(locale, "batch.select.includeSubfolders")}
            onchange={batch.setRecursive}
          />
        </div>
      </div>
    {/if}

    <div class="grid" aria-busy={batch.busy}>
      {#if browser.shown.length > 0}
        <MediaGrid {locale} {browser} toggling disabled={batch.busy} {demoMode} />
      {:else if browser.items.length > 0}
        <EmptyState icon="photoVideo" text={t(locale, "grid.noMatches")}>
          <button type="button" class="ghost-btn" onclick={() => browser.clearFilters()}>
            {t(locale, "grid.clearFilters")}
          </button>
        </EmptyState>
      {:else if !batch.busy}
        <EmptyState icon="photoVideo" text={t(locale, "batch.select.empty")} />
      {/if}
    </div>
  </section>

  <section class="settings" aria-label={t(locale, "batch.settingsTitle")}>
    <BatchSettingsForm
      {locale}
      bind:settings={batch.settings}
      capabilities={batch.capabilities}
      hasVideos={batch.hasVideos || !batch.hasImages}
      hasImages={batch.hasImages || !batch.hasVideos}
      presets={batch.presets}
      activePresetId={batch.presetId}
      onSavePreset={batch.savePreset}
      onDeletePreset={batch.deletePreset}
      onApplyPreset={batch.applyPreset}
      onPickOutputFolder={batch.pickOutputFolder}
      onRequestReplaceMode={batch.askToReplace}
    />
    <div class="detection">
      <span role="status">
        {t(
          locale,
          batch.detecting
            ? "batch.settings.hardwareDetecting"
            : "batch.settings.hardwareDetectHint",
        )}
      </span>
      <button
        type="button"
        class="ghost-btn small"
        disabled={batch.detecting || demoMode}
        onclick={batch.detectAgain}
      >
        {t(locale, "batch.settings.hardwareDetect")}
      </button>
    </div>
  </section>

  {#if jobs.shown.length > 0}
    <section class="job-queue" aria-labelledby="job-queue-title">
      <h2 id="job-queue-title">{t(locale, "jobs.title")}</h2>
      <JobList folded />
    </section>
  {/if}

  <footer>
    <div class="summary" role="status">
      <span>
        {format(locale, "batch.select.selected", {
          count: batch.selectedItems.length,
          size: formatSize(batch.bytes),
        })}
        {#if browser.selectedOutOfSight > 0}
          {format(locale, "grid.outOfSight", { count: browser.selectedOutOfSight })}
        {/if}
      </span>
      {#if batch.estimate}
        {@const { bytes_before, estimated_bytes_after, sampled_files, total_files, failed_samples } =
          batch.estimate}
        <span class="estimate" title={t(locale, "batch.estimate.title")}>
          <span class="scale" aria-hidden="true">
            <span style:--part={Math.min(1, estimated_bytes_after / Math.max(1, bytes_before))}></span>
          </span>
          {formatSize(bytes_before)} → {formatSize(estimated_bytes_after)}
          <small>
            {format(locale, "batch.estimate.samples", {
              sampled: sampled_files,
              total: total_files,
            })}
            {#if failed_samples > 0}
              {format(locale, "batch.estimate.failed", { count: failed_samples })}
            {/if}
          </small>
        </span>
      {/if}
    </div>
    <button
      type="button"
      class="ghost-btn"
      disabled={!batch.canStart || batch.estimating || demoMode}
      onclick={batch.estimateSize}
    >
      {t(locale, batch.estimating ? "batch.estimate.running" : "batch.estimate.action")}
    </button>
    <button
      type="button"
      class={batch.replaces ? "danger-btn" : "primary-btn"}
      disabled={!batch.canStart}
      onclick={batch.start}
    >
      <Icon name="compress" />
      {#if batch.selectedItems.length === 0}
        {t(locale, "batch.run.startNothing")}
      {:else}
        {format(locale, batch.replaces ? "batch.run.startReplace" : "batch.run.start", {
          count: batch.selectedItems.length,
        })}
      {/if}
    </button>
  </footer>
</main>

<BatchReplaceConfirmDialog
  {locale}
  open={!!batch.replacing}
  fileCount={batch.replacing?.count ?? 0}
  totalBytes={batch.replacing?.bytes ?? 0}
  backupFolders={batch.replacing?.folders ?? []}
  undoIn={batch.replacing?.undoIn ?? null}
  onConfirm={batch.confirmReplacing}
  onCancel={batch.keepOriginals}
/>

<style>
  .batch-view {
    flex: 1;
    display: grid;
    grid-template: auto minmax(0, 1fr) auto auto / minmax(0, 1fr) clamp(300px, 32vw, 400px);
    grid-template-areas:
      "problem problem"
      "files settings"
      "jobs settings"
      "footer footer";
    min-height: 0;
  }

  .batch-view:focus {
    outline: none;
  }

  .problem {
    grid-area: problem;
    margin: 0;
    padding: 8px 16px;
    border-bottom: 1px solid var(--danger-line);
    background: var(--danger-soft);
    font-size: var(--size-md);
  }

  .files {
    grid-area: files;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }

  .source,
  .choose,
  .tools {
    flex: none;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    padding: 8px 16px 0;
  }

  .path {
    flex: 1 1 8rem;
    min-width: 0;
    overflow: hidden;
    font-size: var(--size-md);
    text-overflow: ellipsis;
    white-space: nowrap;
    /* The end of a long path is the useful half. */
    direction: rtl;
    text-align: left;
  }

  .path.none {
    direction: ltr;
    color: var(--muted);
  }

  .extra {
    flex: none;
    color: var(--muted);
    font-size: var(--size-sm);
  }

  .tools {
    container-type: inline-size;
  }

  .tools :global(.media-toolbar) {
    flex: 1;
  }

  .recursive {
    margin-left: auto;
  }

  .grid {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-height: 0;
    margin-top: 8px;
    padding: 8px 16px 12px;
    overflow-y: auto;
  }

  .grid :global(.media-grid) {
    flex: none;
  }

  .settings {
    grid-area: settings;
    min-height: 0;
    padding: 16px 16px 16px 16px;
    overflow-y: auto;
    border-left: 1px solid var(--border);
    background: var(--bg-elevated);
  }

  .detection {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    margin-top: 16px;
    color: var(--muted);
    font-size: var(--size-sm);
  }

  .detection button {
    flex: none;
  }

  .job-queue {
    grid-area: jobs;
    max-height: 34vh;
    padding: 8px 16px 12px;
    overflow-y: auto;
    border-top: 1px solid var(--border);
  }

  h2 {
    margin: 0 0 8px;
    font-size: var(--size-md);
  }

  footer {
    grid-area: footer;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 16px;
    border-top: 1px solid var(--border);
  }

  footer button {
    flex: none;
  }

  .summary {
    flex: 1;
    display: flex;
    flex-wrap: wrap;
    gap: 0 16px;
    min-width: 0;
    color: var(--muted);
    font-size: var(--size-sm);
    font-variant-numeric: tabular-nums;
  }

  .estimate {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0 8px;
    color: var(--text);
  }

  /* What it would take, of what it takes now. */
  .scale {
    width: 96px;
    height: 6px;
    overflow: hidden;
    border-radius: 3px;
    background: var(--surface-hover);
  }

  .scale > span {
    display: block;
    height: 100%;
    background: var(--success);
    transform: scaleX(var(--part));
    transform-origin: left;
    animation: grow 420ms var(--out);
  }

  @keyframes grow {
    from {
      transform: scaleX(1);
    }
  }

  small {
    color: var(--muted);
  }
</style>
