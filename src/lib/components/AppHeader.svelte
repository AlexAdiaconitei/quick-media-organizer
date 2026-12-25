<script lang="ts">
  import JobsButton from "./JobsButton.svelte";
  import { format, t } from "../i18n";
  import { getApp } from "../state/app.svelte";

  const app = getApp();
  const { home, jobs, preferences, updates, workspace } = app;

  const locale = $derived(preferences.locale);
  const progress = $derived(workspace.progress);
  const inWorkspace = $derived(app.view === "workspace" || app.view === "grid");
  const folderPath = $derived(workspace.data.folder_path ?? "");
  const folderName = $derived(
    home.find(workspace.data.workspace_id)?.name ??
      folderPath.split(/[/\\]/).findLast(Boolean) ??
      "",
  );
</script>

<header class="app-header">
  {#if inWorkspace}
    <div class="brand">
      <button
        class="ghost-btn home-btn"
        title={t(locale, "home.backHint")}
        disabled={app.chromeDisabled}
        onclick={app.goHome}
      >
        <span aria-hidden="true">←</span>
        {t(locale, "home.back")}
      </button>
      <div class="folder-name" title={folderPath}>{folderName}</div>
    </div>

    <div class="progress-wrap">
      <div class="progress-bar">
        <div class="progress-fill" style:width={`${progress.percent}%`}></div>
      </div>
      <div class="progress-label">{progress.current} / {progress.total}</div>
    </div>
  {:else if app.view === "batch"}
    <div class="brand">
      <button class="ghost-btn home-btn" title={t(locale, "batch.backHint")} onclick={app.closeBatch}>
        <span aria-hidden="true">←</span>
        {t(locale, "editor.back")}
      </button>
      <h1 class="folder-name">{t(locale, "batch.title")}</h1>
    </div>
  {:else}
    <div class="brand">
      <div class="brand-mark" aria-hidden="true">◈</div>
      <div>{t(locale, "appTitle")}</div>
    </div>
  {/if}

  <div class="toolbar-actions">
    {#if inWorkspace}
      <div class="view-switch" role="group" aria-label={t(locale, "grid.switch")}>
        <button
          aria-pressed={app.view === "workspace"}
          aria-label={t(locale, "grid.reviewView")}
          title="{t(locale, 'grid.reviewView')} (G)"
          disabled={app.chromeDisabled}
          onclick={app.closeGrid}
        >
          <svg viewBox="0 0 16 16" aria-hidden="true"><rect x="2" y="3" width="12" height="10" rx="1.5" /></svg>
        </button>
        <button
          aria-pressed={app.view === "grid"}
          aria-label={t(locale, "grid.gridView")}
          title="{t(locale, 'grid.gridView')} (G)"
          disabled={app.chromeDisabled}
          onclick={app.openGrid}
        >
          <svg viewBox="0 0 16 16" aria-hidden="true">
            <rect x="2" y="2" width="5" height="5" rx="1" /><rect x="9" y="2" width="5" height="5" rx="1" />
            <rect x="2" y="9" width="5" height="5" rx="1" /><rect x="9" y="9" width="5" height="5" rx="1" />
          </svg>
        </button>
      </div>
    {/if}
    {#if app.reviewing && workspace.data.current_index > 0}
      <button
        class="ghost-btn"
        aria-label={t(locale, "restartQueue")}
        title={t(locale, "restartQueue")}
        onclick={workspace.restart}
      >
        <span class="short" aria-hidden="true">↺</span>
        <span class="optional">{t(locale, "restartQueue")}</span>
      </button>
    {/if}
    <JobsButton />
    <div class="locale-switch">
      <button class:active={locale === "en"} onclick={() => preferences.changeLocale("en")}>EN</button>
      <button class:active={locale === "es"} onclick={() => preferences.changeLocale("es")}>ES</button>
    </div>
    {#if updates.available}
      <button
        class="ghost-btn update-chip"
        aria-label={t(locale, "update.available")}
        onclick={() => (updates.dialogOpen = true)}
        title={format(locale, "update.versions", {
          current: updates.available.currentVersion,
          next: updates.available.version,
        })}
      >
        <span class="update-dot" aria-hidden="true"></span>
        <span class="optional">{t(locale, "update.available")}</span>
      </button>
    {/if}
    {#if !inWorkspace}
      <button class="ghost-btn" onclick={app.openHelp}>{t(locale, "shortcuts.help")}</button>
    {/if}
    {#if !preferences.showWelcome}
      {#if app.view !== "batch"}
        <button class="ghost-btn" onclick={app.openBatch} disabled={app.chromeDisabled}>
          {t(locale, "batch.open")}
        </button>
      {/if}
      <button class="ghost-btn" onclick={app.openOptions} disabled={app.chromeDisabled}>
        {t(locale, "shortcuts.options")}
      </button>
    {/if}
    {#if app.view !== "batch"}
      <button class="primary-btn" onclick={workspace.openDialog}>{t(locale, "openFolder")}</button>
    {/if}
  </div>
</header>
