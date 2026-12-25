<script lang="ts">
  import Icon from "./Icon.svelte";
  import { format, t } from "../i18n";
  import { getApp } from "../state/app.svelte";

  const app = getApp();
  const { preferences, workspace } = app;

  const locale = $derived(preferences.locale);
  const armedFolder = $derived(workspace.data.armed_folder);
</script>

{#if armedFolder && app.reviewing}
  <div class="armed-banner" title={armedFolder}>
    <Icon name="folderOpen" />
    <span>{format(locale, "armedBanner", { folder: armedFolder })}</span>
  </div>
{/if}

{#if workspace.resumeBanner && app.reviewing}
  <div class="resume-banner">
    <Icon name="clock" />
    <span>
      {format(locale, "sessionResumeBanner", {
        current: workspace.progress.current,
        total: workspace.progress.total,
      })}
    </span>
    <div class="resume-banner-actions">
      <button type="button" class="ghost-btn small" onclick={workspace.restart}>
        <Icon name="restart" size={16} />
        {t(locale, "restartQueue")}
      </button>
      <button type="button" class="primary-btn small" onclick={() => (workspace.resumeBanner = false)}>
        {t(locale, "sessionResumeContinue")}
      </button>
    </div>
  </div>
{/if}
