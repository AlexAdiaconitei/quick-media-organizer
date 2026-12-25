<script lang="ts">
  import MetadataPanel from "./MetadataPanel.svelte";
  import QuickOptimize from "./QuickOptimize.svelte";
  import RenameInput from "./RenameInput.svelte";
  import VideoTrimPanel from "./VideoTrimPanel.svelte";
  import WorkspaceShortcutBar from "./WorkspaceShortcutBar.svelte";
  import { t } from "../i18n";
  import { getApp } from "../state/app.svelte";

  const app = getApp();
  const { jobs, notices, preferences, workspace } = app;

  const locale = $derived(preferences.locale);
  const item = $derived(workspace.data.item);
</script>

<aside class="side-panel">
  <div class="control-panel">
    <div class="panel-tabs" role="tablist">
      <button
        type="button"
        role="tab"
        aria-selected={workspace.panelTab === "rename"}
        class:active={workspace.panelTab === "rename"}
        onclick={() => (workspace.panelTab = "rename")}
      >
        {t(locale, "sidePanel.tabRename")}
        {#if workspace.pendingTrim}
          <span class="tab-dot" aria-hidden="true"></span>
        {/if}
      </button>
      <button
        type="button"
        role="tab"
        aria-selected={workspace.panelTab === "optimize"}
        class:active={workspace.panelTab === "optimize"}
        onclick={() => (workspace.panelTab = "optimize")}
      >
        {t(locale, "sidePanel.tabOptimize")}
      </button>
    </div>

    <div class="panel-tab-body" class:hidden={workspace.panelTab !== "rename"}>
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

    <div class="panel-tab-body" class:hidden={workspace.panelTab !== "optimize"}>
      <QuickOptimize
        {locale}
        {item}
        bind:settings={jobs.quickSettings}
        activePresetId={jobs.quickPresetId}
        disabled={app.workspaceDisabled}
        onOptimize={() => jobs.openFor(item, true)}
        onAdvanced={() => jobs.openFor(item)}
      />
    </div>
  </div>
  {#if app.sidebarLayout}
    <WorkspaceShortcutBar vertical />
  {/if}
</aside>
