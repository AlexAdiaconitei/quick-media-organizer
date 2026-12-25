<script lang="ts">
  import { format, t } from "../i18n";
  import { getApp } from "../state/app.svelte";

  const app = getApp();
  const { preferences, workspace } = app;

  const locale = $derived(preferences.locale);
  const armedFolder = $derived(workspace.data.armed_folder);
</script>

{#if armedFolder && app.reviewing}
  <div class="armed-banner" title={armedFolder}>
    {format(locale, "armedBanner", { folder: armedFolder })}
  </div>
{/if}

{#if workspace.resumeBanner && app.reviewing}
  <div class="resume-banner">
    <span>
      {format(locale, "sessionResumeBanner", {
        current: workspace.progress.current,
        total: workspace.progress.total,
      })}
    </span>
    <div class="resume-banner-actions">
      <button class="primary-btn" onclick={workspace.restart}>
        {t(locale, "restartQueue")}
      </button>
      <button class="ghost-btn" onclick={() => (workspace.resumeBanner = false)}>
        {t(locale, "sessionResumeContinue")}
      </button>
    </div>
  </div>
{/if}
