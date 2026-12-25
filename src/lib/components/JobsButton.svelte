<script lang="ts">
  /// How the jobs are going, on every screen. It opens the list of them.
  import { isProblem } from "../batch";
  import { format, t } from "../i18n";
  import { getApp } from "../state/app.svelte";

  const app = getApp();
  const { jobs, preferences } = app;

  const locale = $derived(preferences.locale);
  const percent = $derived(jobs.current ? Math.floor(jobs.current.progress * 100) : null);
  const problems = $derived(
    jobs.shown.filter(
      (job) => !job.running && (jobs.unrecorded.includes(job.job_id) || job.items.some(isProblem)),
    ).length,
  );
  const waiting = $derived(jobs.running && jobs.pending.every((job) => job.waiting_for));
  const state = $derived.by(() => {
    const parts = [];
    if (waiting) parts.push(t(locale, "jobs.waiting"));
    else if (jobs.running) {
      parts.push(format(locale, "jobs.working", { percent: percent ?? 0, count: jobs.pending.length }));
    }
    if (problems > 0) parts.push(format(locale, "jobs.problems", { count: problems }));
    return parts.join(", ") || t(locale, "jobs.over");
  });
</script>

{#if jobs.shown.length > 0}
  <button
    type="button"
    class="ghost-btn jobs-button"
    aria-expanded={jobs.panelOpen}
    aria-label={format(locale, "jobs.button", { state })}
    title={format(locale, "jobs.button", { state })}
    bind:this={jobs.button}
    onclick={app.toggleJobs}
  >
    <svg viewBox="0 0 20 20" aria-hidden="true">
      <circle class="track" cx="10" cy="10" r="8" />
      {#if jobs.running}
        <circle
          class="arc"
          cx="10"
          cy="10"
          r="8"
          pathLength="100"
          stroke-dasharray="{waiting ? 0 : Math.max(4, percent ?? 0)} 100"
        />
      {:else if problems === 0}
        <path class="arc" d="m6.5 10.3 2.4 2.4 4.6-5" />
      {/if}
      {#if waiting || (!jobs.running && problems > 0)}
        <path class="arc" d="M10 6v4.6M10 13.6v.2" />
      {/if}
    </svg>
    <span class="optional">{t(locale, "jobs.title")}</span>
    {#if jobs.pending.length > 1}<span class="count" data-count={jobs.pending.length}></span>{/if}
    {#if problems > 0}<span class="problem-dot"></span>{/if}
  </button>
{/if}

<style>
  .jobs-button {
    position: relative;
    display: inline-flex;
    align-items: center;
    gap: 0.45rem;
    white-space: nowrap;
  }

  :global(.editor) .jobs-button {
    padding: 0.45rem 0.9rem;
    font-size: 0.86rem;
  }

  .jobs-button[aria-expanded="true"] {
    background: var(--accent-soft);
  }

  svg {
    width: 1.05rem;
    height: 1.05rem;
    fill: none;
    stroke-width: 2.4;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  circle {
    transform: rotate(-90deg);
    transform-origin: center;
  }

  .track {
    stroke: var(--border-strong);
  }

  .arc {
    stroke: var(--accent-strong);
  }

  /* Drawn, not written: the name of the button says it in words. */
  .count::before {
    content: attr(data-count);
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }

  .problem-dot {
    position: absolute;
    top: 1px;
    right: 5px;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--danger);
  }
</style>
