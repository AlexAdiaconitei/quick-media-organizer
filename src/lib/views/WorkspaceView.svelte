<script lang="ts">
  import PhotoViewer from "../components/PhotoViewer.svelte";
  import SidePanel from "../components/SidePanel.svelte";
  import { format, t } from "../i18n";
  import { getApp } from "../state/app.svelte";

  const app = getApp();
  const { jobs, notices, preferences, workspace } = app;

  const locale = $derived(preferences.locale);
</script>

{#if workspace.finished}
  <div class="empty-state">
    <div class="welcome-card session-complete-card">
      <h2>
        {workspace.data.total === 0 ? t(locale, "emptyQueue") : t(locale, "sessionReachedEnd")}
      </h2>
      <p class="session-stats-line">
        {format(locale, "sessionStats", { ...workspace.data.stats })}
      </p>
      <div class="modal-actions">
        <button class="primary-btn" onclick={workspace.restart}>
          {t(locale, "restartQueue")}
        </button>
        {#if workspace.data.total > 0}
          <button class="ghost-btn" onclick={workspace.keepReviewing}>
            {t(locale, "continueReviewing")}
          </button>
        {/if}
        <button class="ghost-btn" onclick={workspace.openDialog}>
          {t(locale, "openFolder")}
        </button>
        <button class="ghost-btn" onclick={jobs.openPanel}>
          {t(locale, "batch.open")}
        </button>
      </div>
    </div>
  </div>
{:else}
  <section class="workspace">
    <div class="preview-column">
      <PhotoViewer
        {locale}
        item={workspace.data.item}
        bind:videoRef={workspace.video}
        demoMode={!!app.screenshotMode}
        videoWithSound={preferences.videoWithSound}
        startAt={workspace.takeResumeTime}
        onError={(message) => notices.fail(message)}
      />
    </div>
    <SidePanel />
  </section>
{/if}
