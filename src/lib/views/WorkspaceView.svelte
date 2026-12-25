<script lang="ts">
  import Icon from "../components/Icon.svelte";
  import PhotoViewer from "../components/PhotoViewer.svelte";
  import SidePanel from "../components/SidePanel.svelte";
  import { t } from "../i18n";
  import { getApp } from "../state/app.svelte";

  const app = getApp();
  const { notices, preferences, workspace } = app;

  const STATS = ["renamed", "moved", "trashed", "skipped"] as const;

  const locale = $derived(preferences.locale);
</script>

{#if workspace.finished}
  <div class="empty-state">
    <div class="welcome-card session-complete-card">
      <Icon name="check" size={40} draw />
      <h2>
        {workspace.data.total === 0 ? t(locale, "emptyQueue") : t(locale, "sessionReachedEnd")}
      </h2>
      <dl class="session-stats">
        {#each STATS as stat (stat)}
          <div>
            <dt>{t(locale, `sessionStat.${stat}`)}</dt>
            <dd>{workspace.data.stats[stat]}</dd>
          </div>
        {/each}
      </dl>
      <div class="modal-actions">
        <button type="button" class="primary-btn" onclick={workspace.restart}>
          <Icon name="restart" />
          {t(locale, "restartQueue")}
        </button>
        {#if workspace.data.total > 0}
          <button type="button" class="ghost-btn" onclick={workspace.keepReviewing}>
            <Icon name="back" />
            {t(locale, "continueReviewing")}
          </button>
        {/if}
        <button type="button" class="ghost-btn" onclick={workspace.openDialog}>
          <Icon name="folderOpen" />
          {t(locale, "openFolder")}
        </button>
        <button type="button" class="ghost-btn" onclick={app.openBatch}>
          <Icon name="compress" />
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
        arrival={workspace.arrival}
        onError={(message) => notices.fail(message)}
      />
    </div>
    <SidePanel />
  </section>
{/if}
