<script lang="ts">
  import Icon from "./Icon.svelte";
  import JobsButton from "./JobsButton.svelte";
  import Logo from "./Logo.svelte";
  import Segmented from "./Segmented.svelte";
  import { format, t } from "../i18n";
  import { modLabel } from "../shortcuts";
  import { getApp } from "../state/app.svelte";
  import type { Locale } from "../types";

  const app = getApp();
  const { home, preferences, updates, workspace } = app;

  const locale = $derived(preferences.locale);
  const progress = $derived(workspace.progress);
  const inWorkspace = $derived(app.view === "workspace" || app.view === "grid");
  const folderPath = $derived(workspace.data.folder_path ?? "");
  const folderName = $derived(
    home.find(workspace.data.workspace_id)?.name ??
      folderPath.split(/[/\\]/).findLast(Boolean) ??
      "",
  );
  const LANGUAGES: { value: Locale; label: string }[] = [
    { value: "en", label: "EN" },
    { value: "es", label: "ES" },
  ];
</script>

<header class="app-header">
  {#if inWorkspace}
    <div class="brand">
      <button
        type="button"
        class="icon-btn"
        aria-label={t(locale, "home.back")}
        title={t(locale, "home.backHint")}
        disabled={app.chromeDisabled}
        onclick={app.goHome}
      >
        <Icon name="back" />
      </button>
      <div class="folder-name" title={folderPath}>{folderName}</div>
    </div>

    <Segmented
      class="view-switch"
      label={t(locale, "grid.switch")}
      value={app.view === "grid" ? "grid" : "workspace"}
      disabled={app.chromeDisabled}
      options={[
        {
          value: "workspace",
          label: t(locale, "grid.reviewTab"),
          icon: "photo",
          title: `${t(locale, "grid.reviewView")} (G)`,
        },
        {
          value: "grid",
          label: t(locale, "grid.title"),
          icon: "grid",
          title: `${t(locale, "grid.gridView")} (G)`,
        },
      ]}
      onchange={(view) => (view === "grid" ? app.openGrid() : app.closeGrid())}
    />
  {:else if app.view === "batch"}
    <div class="brand">
      <button
        type="button"
        class="icon-btn"
        aria-label={t(locale, "editor.back")}
        title={t(locale, "batch.backHint")}
        onclick={app.closeBatch}
      >
        <Icon name="back" />
      </button>
      <h1 class="folder-name">{t(locale, "batch.title")}</h1>
    </div>
  {:else}
    <div class="brand">
      <Logo />
      <div>{t(locale, "appTitle")}</div>
    </div>
  {/if}

  <div class="toolbar-actions">
    {#if inWorkspace}
      <div class="progress-wrap">
        <div class="progress-label">
          {format(locale, "progress", { current: progress.current, total: progress.total })}
        </div>
        <div class="progress-bar" aria-hidden="true">
          <div class="progress-fill" style:--done={progress.percent / 100}></div>
        </div>
      </div>
    {/if}
    {#if app.reviewing && workspace.data.current_index > 0}
      <button
        type="button"
        class="icon-btn"
        aria-label={t(locale, "restartQueue")}
        title={t(locale, "restartQueue")}
        onclick={workspace.restart}
      >
        <Icon name="restart" />
      </button>
    {/if}
    <JobsButton />
    {#if updates.available}
      <button
        type="button"
        class="icon-btn update-chip"
        aria-label={t(locale, "update.available")}
        title={format(locale, "update.versions", {
          current: updates.available.currentVersion,
          next: updates.available.version,
        })}
        onclick={() => (updates.dialogOpen = true)}
      >
        <Icon name="download" />
      </button>
    {/if}
    {#if app.view === "home"}
      <Segmented
        class="locale-switch"
        label={t(locale, "options.language")}
        value={locale}
        options={LANGUAGES}
        onchange={(next) => void preferences.changeLocale(next)}
      />
    {/if}
    {#if inWorkspace || preferences.showWelcome}
      <button
        type="button"
        class="icon-btn"
        aria-label={t(locale, "openFolder")}
        title={t(locale, "openFolder")}
        onclick={workspace.openDialog}
      >
        <Icon name="folderOpen" />
      </button>
    {/if}
    {#if !preferences.showWelcome && app.view !== "batch"}
      <button
        type="button"
        class="icon-btn batch-btn"
        aria-label={t(locale, "batch.open")}
        title="{t(locale, 'batch.open')} ({modLabel('B')})"
        disabled={app.chromeDisabled}
        onclick={app.openBatch}
      >
        <Icon name="optimize" />
        <span>{t(locale, "sidePanel.tabOptimize")}</span>
      </button>
    {/if}
    <button
      type="button"
      class="icon-btn"
      aria-label={t(locale, "shortcuts.help")}
      title="{t(locale, 'shortcuts.help')} (?)"
      onclick={app.openHelp}
    >
      <Icon name="help" />
    </button>
    {#if !preferences.showWelcome}
      <button
        type="button"
        class="icon-btn"
        aria-label={t(locale, "shortcuts.options")}
        title="{t(locale, 'shortcuts.options')} ({modLabel('O')})"
        disabled={app.chromeDisabled}
        onclick={app.openOptions}
      >
        <Icon name="settings" />
      </button>
    {/if}
  </div>
</header>

<style>
  /* The least known of these icons says its name if there is room. */
  @media (min-width: 1101px) {
    .batch-btn {
      width: auto;
      padding: 0 12px;
    }
  }

  @media (max-width: 1100px) {
    .batch-btn span {
      display: none;
    }
  }
</style>
