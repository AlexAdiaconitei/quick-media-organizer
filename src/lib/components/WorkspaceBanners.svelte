<script lang="ts">
  import { format, t } from "../i18n";
  import { getApp } from "../state/app.svelte";

  const { preferences, workspace } = getApp();

  const locale = $derived(preferences.locale);
  const armedFolder = $derived(workspace.data.armed_folder);
</script>

{#if armedFolder && workspace.ready}
  <div class="armed-banner" title={armedFolder}>
    {format(locale, "armedBanner", { folder: armedFolder })}
  </div>
{/if}

{#if workspace.resumeBanner && workspace.ready}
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
