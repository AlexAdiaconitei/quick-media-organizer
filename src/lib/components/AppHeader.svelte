<script lang="ts">
  import { format, t } from "../i18n";
  import { getApp } from "../state/app.svelte";

  const app = getApp();
  const { jobs, preferences, updates, workspace } = app;

  const locale = $derived(preferences.locale);
  const progress = $derived(workspace.progress);
</script>

<header class="app-header">
  <div class="brand">
    <div class="brand-mark">◈</div>
    <div>{t(locale, "appTitle")}</div>
  </div>

  <div class="progress-wrap">
    <div class="progress-bar">
      <div class="progress-fill" style:width={`${progress.percent}%`}></div>
    </div>
    <div class="progress-label">{progress.current} / {progress.total}</div>
  </div>

  <div class="toolbar-actions">
    {#if workspace.ready && workspace.data.current_index > 0}
      <button class="ghost-btn" onclick={workspace.restart}>
        {t(locale, "restartQueue")}
      </button>
    {/if}
    <div class="locale-switch">
      <button class:active={locale === "en"} onclick={() => preferences.changeLocale("en")}>EN</button>
      <button class:active={locale === "es"} onclick={() => preferences.changeLocale("es")}>ES</button>
    </div>
    {#if updates.available}
      <button
        class="ghost-btn update-chip"
        onclick={() => (updates.dialogOpen = true)}
        title={format(locale, "update.versions", {
          current: updates.available.currentVersion,
          next: updates.available.version,
        })}
      >
        <span class="update-dot" aria-hidden="true"></span>
        {t(locale, "update.available")}
      </button>
    {/if}
    {#if !preferences.showWelcome}
      <button class="ghost-btn" onclick={jobs.openPanel}>
        {t(locale, "batch.open")}
      </button>
      <button class="ghost-btn" onclick={app.openOptions} disabled={app.chromeDisabled}>
        {t(locale, "shortcuts.options")}
      </button>
    {/if}
    <button class="primary-btn" onclick={workspace.openDialog}>{t(locale, "openFolder")}</button>
  </div>
</header>
