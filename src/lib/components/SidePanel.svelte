<script lang="ts">
  import MetadataPanel from "./MetadataPanel.svelte";
  import QuickOptimize from "./QuickOptimize.svelte";
  import RenameInput from "./RenameInput.svelte";
  import VideoTrimPanel from "./VideoTrimPanel.svelte";
  import WorkspaceShortcutBar from "./WorkspaceShortcutBar.svelte";
  import { t } from "../i18n";
  import { getApp } from "../state/app.svelte";

  const app = getApp();
  const { batch, jobs, notices, preferences, workspace } = app;

  const locale = $derived(preferences.locale);
  const item = $derived(workspace.data.item);
  const uid = $props.id();
  const TABS = ["rename", "optimize"] as const;

  /// The arrows go from one tab to the other, and Tab into what it shows.
  function onTabKeydown(event: KeyboardEvent) {
    if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) return;
    event.preventDefault();
    event.stopPropagation();
    const other = workspace.panelTab === "rename" ? "optimize" : "rename";
    const next = { Home: "rename", End: "optimize" }[event.key] ?? other;
    workspace.panelTab = next as (typeof TABS)[number];
    document.getElementById(`${uid}-${next}-tab`)?.focus();
  }
</script>

<aside class="side-panel">
  <div class="control-panel">
    <div class="panel-tabs" role="tablist" aria-label={t(locale, "sidePanel.tabs")}>
      {#each TABS as tab (tab)}
        <button
          type="button"
          role="tab"
          id="{uid}-{tab}-tab"
          aria-controls="{uid}-{tab}"
          aria-selected={workspace.panelTab === tab}
          tabindex={workspace.panelTab === tab ? 0 : -1}
          class:active={workspace.panelTab === tab}
          onkeydown={onTabKeydown}
          onclick={() => (workspace.panelTab = tab)}
        >
          {t(locale, tab === "rename" ? "sidePanel.tabRename" : "sidePanel.tabOptimize")}
          {#if tab === "rename" && workspace.pendingTrim}
            <span class="tab-dot" aria-hidden="true"></span>
          {/if}
        </button>
      {/each}
    </div>

    <div
      class="panel-tab-body"
      role="tabpanel"
      id="{uid}-rename"
      aria-labelledby="{uid}-rename-tab"
      hidden={workspace.panelTab !== "rename"}
    >
      <RenameInput
        {locale}
        bind:value={workspace.renameValue}
        bind:inputRef={workspace.renameInput}
        armedFolder={workspace.data.armed_folder}
        compact={app.sidebarLayout}
        pendingTrim={workspace.pendingTrim}
      />
      <MetadataPanel {locale} {item} bind:visible={preferences.showMetadata} />
      {#if item?.is_video}
        <VideoTrimPanel
          bind:this={workspace.trimPanel}
          {locale}
          bind:videoRef={workspace.video}
          bind:pendingTrim={workspace.pendingTrim}
          ffmpegAvailable={workspace.ffmpegAvailable}
          disabled={app.workspaceDisabled}
          screenshotDemo={app.screenshotMode === "workspace-video"}
          notice={notices.trim}
          takeMarks={workspace.takeResumeTrim}
          onApply={workspace.trimVideo}
          onOpenEditor={app.editCurrent}
        />
      {/if}
    </div>

    <div
      class="panel-tab-body"
      role="tabpanel"
      id="{uid}-optimize"
      aria-labelledby="{uid}-optimize-tab"
      hidden={workspace.panelTab !== "optimize"}
    >
      <QuickOptimize
        {locale}
        {item}
        bind:settings={jobs.quickSettings}
        activePresetId={jobs.quickPresetId}
        disabled={app.workspaceDisabled || batch.busy}
        onOptimize={() => batch.optimizeNow(item)}
        onAdvanced={app.optimizeCurrent}
      />
    </div>
  </div>
  {#if app.sidebarLayout}
    <WorkspaceShortcutBar vertical />
  {/if}
</aside>
