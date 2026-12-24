<script lang="ts">
  import WelcomeScreen from "../components/WelcomeScreen.svelte";
  import { t } from "../i18n";
  import { getApp } from "../state/app.svelte";

  const app = getApp();
  const { jobs, preferences, workspace } = app;

  const locale = $derived(preferences.locale);
</script>

{#if preferences.showWelcome}
  <WelcomeScreen
    {locale}
    bind:dontShowAgain={preferences.dontShowAgain}
    onStart={() => void app.finishWelcome()}
    hideSupport={!!app.screenshotMode}
  />
{:else}
  <div class="empty-state">
    <div class="welcome-card">
      <h2>{t(locale, "noFolder")}</h2>
      <div class="modal-actions">
        <button class="primary-btn" onclick={workspace.openDialog}>{t(locale, "openFolder")}</button>
        <button class="ghost-btn" onclick={jobs.openPanel}>
          {t(locale, "batch.open")}
        </button>
        <button class="ghost-btn" onclick={app.openOptions} disabled={app.chromeDisabled}>
          {t(locale, "shortcuts.options")}
        </button>
      </div>
    </div>
  </div>
{/if}
