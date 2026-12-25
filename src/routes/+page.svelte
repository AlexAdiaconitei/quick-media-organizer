<script lang="ts">
  import { onMount } from "svelte";

  import AppHeader from "$lib/components/AppHeader.svelte";
  import BlockProgress from "$lib/components/BlockProgress.svelte";
  import BatchPanel from "$lib/components/BatchPanel.svelte";
  import BulkRenameDialog from "$lib/components/BulkRenameDialog.svelte";
  import ConfirmDialog from "$lib/components/ConfirmDialog.svelte";
  import FolderPicker from "$lib/components/FolderPicker.svelte";
  import HelpOverlay from "$lib/components/HelpOverlay.svelte";
  import OptionsPanel from "$lib/components/OptionsPanel.svelte";
  import Toast from "$lib/components/Toast.svelte";
  import UpdateDialog from "$lib/components/UpdateDialog.svelte";
  import WorkspaceBanners from "$lib/components/WorkspaceBanners.svelte";
  import WorkspaceShortcutBar from "$lib/components/WorkspaceShortcutBar.svelte";
  import { translate } from "$lib/i18n";
  import { appShortcuts } from "$lib/keyboard/contexts";
  import { createKeyHandler } from "$lib/keyboard/registry";
  import { App, setApp } from "$lib/state/app.svelte";
  import EditorView from "$lib/views/EditorView.svelte";
  import GridView from "$lib/views/GridView.svelte";
  import HomeView from "$lib/views/HomeView.svelte";
  import WorkspaceView from "$lib/views/WorkspaceView.svelte";

  const app = new App();
  setApp(app);
  const { folderPicker, home, jobs, notices, organizer, preferences, updates, workspace } = app;

  const locale = $derived(preferences.locale);
  const demoMode = !!app.screenshotMode;
  const handleKeydown = createKeyHandler(appShortcuts(app));

  preferences.autosave();

  // Not `<svelte:window>`: that one registers before the dialogs' own
  // listeners. The Escape that makes the folder picker ask "discard?" would
  // then open the question here and be answered by it straight away.
  onMount(() => {
    app.start();
    window.addEventListener("keydown", handleKeydown);
    return () => {
      window.removeEventListener("keydown", handleKeydown);
      app.stop();
    };
  });
</script>

<svelte:window
  onfocus={() => {
    // A disk may have been connected or removed meanwhile.
    if (app.started && !demoMode && app.view === "home") void home.refresh();
  }}
/>

{#if app.started}
  <div
    class="app-shell"
    class:layout-sidebar={app.sidebarLayout}
    class:layout-bottom={preferences.layoutMode === "bottom" && workspace.ready}
    class:screenshot-demo={demoMode && app.screenshotMode !== "welcome"}
    data-screenshot-ready={app.screenshotMode ?? undefined}
  >
    {#if app.view !== "editor"}
      <AppHeader />
      <WorkspaceBanners />
    {/if}

    {#if app.editing}
      <!-- Another video is another session, with its own player and history. -->
      {#key app.editing}
        <EditorView editing={app.editing} />
      {/key}
    {:else if app.view === "home"}
      <HomeView />
    {:else if app.view === "workspace"}
      <WorkspaceView />
    {:else}
      <GridView />
    {/if}

    {#if app.view === "workspace" && !app.sidebarLayout}
      <WorkspaceShortcutBar vertical={false} />
    {/if}
  </div>

  <!-- Errors from the backend are message keys; other text comes out as it is. -->
  <Toast message={translate(locale, notices.message)} error={notices.isError} onDismiss={notices.dismiss} />
{/if}

<!-- Always here, closed: their key listeners have to be older than the one in
     `onMount`, see there. -->
<FolderPicker
  {locale}
  open={folderPicker.open}
  bind:query={folderPicker.query}
  bind:selected={folderPicker.selection}
  favorites={workspace.data.favorite_folders}
  recent={workspace.data.recent_folders}
  existing={workspace.data.existing_subfolders}
  title={folderPicker.choosing?.title}
  onConfirm={folderPicker.confirm}
  onClose={folderPicker.close}
  onToggleFavorite={workspace.toggleFavorite}
/>

{#if organizer.rename}
  <BulkRenameDialog
    {locale}
    rename={organizer.rename}
    warnings={organizer.warnings(organizer.rename.hidden, organizer.rename.plan?.used ?? [])}
    onApply={() => void organizer.applyRename()}
    onClose={organizer.closeRename}
  />
{/if}

{#if workspace.blockShown && workspace.block}
  <BlockProgress
    {locale}
    done={workspace.block.done}
    total={workspace.block.total}
    cancelling={workspace.cancellingBlock}
    onCancel={workspace.cancelBlock}
    onClosed={app.focusMain}
  />
{/if}

<OptionsPanel
  {locale}
  open={app.showOptions}
  hasFolder={!!workspace.data.folder_path}
  bind:sortMode={workspace.data.sort_mode}
  bind:scanRecursive={workspace.data.scan_recursive}
  bind:renameMode={workspace.data.rename_mode}
  bind:layoutMode={preferences.layoutMode}
  bind:videoWithSound={preferences.videoWithSound}
  previewCacheGb={preferences.previewCacheGb}
  onPreviewCacheChange={preferences.changePreviewCache}
  repositoryUrl={updates.repositoryUrl}
  errorLogCount={notices.errorLogCount}
  errorLogPath={notices.errorLogPath}
  storedFiles={app.storedFiles}
  onClose={app.closeOptions}
  onLocaleChange={preferences.changeLocale}
/>

<BatchPanel
  {locale}
  {jobs}
  open={jobs.panelOpen}
  hasQueue={!!workspace.data.folder_path && workspace.data.total > 0}
  queueFolder={workspace.data.folder_path ?? null}
  initialItems={jobs.items}
  initialSettings={jobs.items && !demoMode ? jobs.quickSettings : null}
  autoStart={jobs.autoStart}
  demoStep={jobs.demoStep}
  {demoMode}
  onClose={() => {
    jobs.closePanel();
    app.focusMain();
  }}
  onError={(message) => notices.fail(message)}
/>

<UpdateDialog
  {locale}
  open={updates.dialogOpen}
  update={updates.available}
  releasesUrl={updates.releasesUrl}
  installing={updates.installing}
  progress={updates.progress}
  onInstall={() => void updates.install()}
  onClose={() => (updates.dialogOpen = false)}
/>

<HelpOverlay
  {locale}
  open={app.showHelp}
  repositoryUrl={updates.repositoryUrl}
  onClose={app.closeHelp}
/>

<ConfirmDialog
  {locale}
  open={!!notices.confirm}
  message={notices.confirm?.message ?? ""}
  confirmLabel={notices.confirm?.confirmLabel}
  careful={notices.confirm?.careful}
  onConfirm={() => notices.confirm?.onConfirm()}
  onCancel={notices.cancelConfirm}
/>
