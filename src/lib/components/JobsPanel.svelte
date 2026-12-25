<script lang="ts">
  /// The jobs, over whatever is on screen. It stops nothing: a click outside
  /// closes it.
  import { t } from "../i18n";
  import { getApp } from "../state/app.svelte";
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
      class="close"
      aria-label={t(locale, "common.close")}
      title={t(locale, "common.close")}
      onclick={app.closeJobs}>×</button
    >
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
    top: calc(var(--header-h) + 0.5rem);
    right: 1rem;
    display: flex;
    flex-direction: column;
    width: min(480px, calc(100vw - 2rem));
    max-height: calc(var(--window-h) - var(--header-h) - 1.5rem);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-lg);
    background: var(--bg-elevated);
    box-shadow: var(--shadow);
  }

  .jobs-panel:focus {
    outline: none;
  }

  header {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    padding: 0.75rem 0.75rem 0.6rem 1rem;
  }

  h2 {
    flex: 1;
    margin: 0;
    font-size: 1rem;
  }

  .close {
    width: 1.9rem;
    height: 1.9rem;
    border: 0;
    border-radius: 999px;
    background: none;
    color: var(--text);
    font-size: 1.1rem;
    line-height: 1;
  }

  .close:hover {
    background: var(--surface-hover);
  }

  .list {
    min-height: 0;
    padding: 0 0.75rem 0.75rem;
    overflow-y: auto;
  }

  p {
    margin: 0.75rem 0.25rem 0;
    color: var(--muted);
    font-size: 0.78rem;
    line-height: 1.45;
  }
</style>
