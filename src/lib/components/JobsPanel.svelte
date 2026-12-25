<script lang="ts">
  /// The jobs, over whatever is on screen. It stops nothing: a click outside
  /// closes it.
  import { t } from "../i18n";
  import { getApp } from "../state/app.svelte";
  import Icon from "./Icon.svelte";
  import JobList from "./JobList.svelte";

  const app = getApp();
  const { jobs, preferences } = app;

  const locale = $derived(preferences.locale);
  let panel = $state<HTMLElement>();

  /// The errors are not part of it, but they may be about it.
  const isOutside = (target: EventTarget | null) =>
    target instanceof Element &&
    !panel?.contains(target) &&
    !jobs.button?.contains(target) &&
    !target.closest(".notice-dock");
</script>

<svelte:window onpointerdown={(event) => isOutside(event.target) && jobs.closePanel()} />

<div
  class="jobs-panel"
  role="dialog"
  aria-label={t(locale, "jobs.title")}
  tabindex="-1"
  bind:this={panel}
  {@attach (element) => element.focus({ preventScroll: true })}
  onfocusout={({ relatedTarget }) => {
    // The keyboard went on to what is behind.
    if (relatedTarget && isOutside(relatedTarget)) jobs.closePanel();
  }}
>
  <header>
    <h2>{t(locale, "jobs.title")}</h2>
    {#if jobs.shown.some((job) => !job.running)}
      <button type="button" class="ghost-btn small" onclick={jobs.hideFinished}>
        {t(locale, "jobs.clear")}
      </button>
    {/if}
    <button
      type="button"
      class="icon-btn small"
      aria-label={t(locale, "common.close")}
      title={t(locale, "common.close")}
      onclick={app.closeJobs}
    >
      <Icon name="close" />
    </button>
  </header>
  <div class="list">
    {#if jobs.shown.length > 0}
      <JobList />
      {#if jobs.running}<p>{t(locale, "jobs.hint")}</p>{/if}
    {:else}
      <p>{t(locale, "jobs.empty")}</p>
    {/if}
  </div>
</div>

<style>
  .jobs-panel {
    position: fixed;
    z-index: 40;
    top: calc(var(--header-h) + 8px);
    right: 16px;
    display: flex;
    flex-direction: column;
    width: 480px;
    max-width: calc(100% - 32px);
    max-height: calc(var(--window-h) - var(--header-h) - 24px);
    border-radius: var(--radius-lg);
    background: var(--bg-elevated);
    box-shadow:
      inset 0 0 0 1px var(--border-strong),
      var(--shadow);
    transform-origin: top right;
    animation: unfold 160ms var(--out);
  }

  @keyframes unfold {
    from {
      opacity: 0;
      transform: scale(0.97);
    }
  }

  .jobs-panel:focus {
    outline: none;
  }

  header {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 12px 12px 8px 16px;
  }

  h2 {
    flex: 1;
    margin: 0;
    font-size: var(--size-lg);
  }

  .list {
    min-height: 0;
    padding: 0 12px 12px;
    overflow-y: auto;
  }

  p {
    margin: 12px 4px 0;
    color: var(--muted);
    font-size: var(--size-sm);
    line-height: 1.45;
  }
</style>
