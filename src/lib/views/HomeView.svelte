<script lang="ts">
  import WelcomeScreen from "../components/WelcomeScreen.svelte";
  import WorkspaceMenu from "../components/home/WorkspaceMenu.svelte";
  import WorkspaceRow from "../components/home/WorkspaceRow.svelte";
  import { format, t } from "../i18n";
  import { getApp } from "../state/app.svelte";

  const app = getApp();
  const { home, jobs, preferences, workspace } = app;

  const locale = $derived(preferences.locale);
  const menuFolder = $derived(home.find(home.menu?.id));
  const jobText = $derived.by(() => {
    const job = home.job();
    if (!job) return "";
    const name = home.find(job.workspace_id)?.name ?? "";
    let key = "home.jobPending";
    if (job.waiting_for) key = "home.jobWaiting";
    else if (job.running) key = "home.jobRunning";
    return format(locale, name ? `${key}In` : key, {
      name,
      done: job.done + job.failed + job.skipped,
      total: job.total,
    });
  });
</script>

{#if preferences.showWelcome}
  <WelcomeScreen {locale} onStart={app.closeWelcome} hideSupport={!!app.screenshotMode} />
{:else}
  <main class="home" class:dropping={home.dropping}>
    <div class="content">
      {#if jobText}
        <div class="job" role="status">
          <span>{jobText}</span>
          <button type="button" class="ghost-btn" onclick={jobs.openPanel}>
            {t(locale, "home.jobView")}
          </button>
        </div>
      {/if}

      {#if home.problem && home.items.length === 0}
        <div class="empty" role="alert">
          <h1>{t(locale, "home.title")}</h1>
          <p>{t(locale, home.problem)}</p>
          <div class="empty-actions">
            <button type="button" class="primary-btn" onclick={() => void home.refresh()}>
              {t(locale, "home.retry")}
            </button>
          </div>
        </div>
      {:else if home.items.length === 0}
        <div class="empty">
          <h1>{t(locale, "home.emptyTitle")}</h1>
          <p>{t(locale, "home.emptyText")}</p>
          <div class="empty-actions">
            <button type="button" class="primary-btn" onclick={workspace.openDialog}>
              {t(locale, "openFolder")}
            </button>
            <button type="button" class="ghost-btn" onclick={home.addFolder}>
              {t(locale, "home.add")}
            </button>
            <button
              type="button"
              class="ghost-btn"
              title={t(locale, "home.editVideoHint")}
              onclick={app.pickVideo}
            >
              {t(locale, "home.editVideo")}
            </button>
          </div>
        </div>
      {:else}
        <div class="heading">
          <h1>{t(locale, "home.title")}</h1>
          {#if home.searchable}
            <input
              id="home-search"
              type="search"
              placeholder={t(locale, "home.search")}
              aria-label={t(locale, "home.search")}
              autocomplete="off"
              spellcheck="false"
              bind:value={home.query}
              bind:this={home.searchField}
            />
          {/if}
          <button
            type="button"
            class="ghost-btn"
            title={t(locale, "home.editVideoHint")}
            onclick={app.pickVideo}
          >
            {t(locale, "home.editVideo")}
          </button>
          <button
            type="button"
            class="ghost-btn"
            title={t(locale, "home.addHint")}
            onclick={home.addFolder}
          >
            {t(locale, "home.add")}
          </button>
        </div>

        <ul class="workspace-list" bind:this={home.list}>
          {#each home.shown as folder (folder.id)}
            <WorkspaceRow {folder} />
          {/each}
        </ul>
        {#if home.shown.length === 0}
          <p class="no-matches" role="status">
            {format(locale, "home.noMatches", { query: home.query })}
          </p>
        {/if}

        <p class="keys" aria-hidden="true">
          <span><kbd>↑</kbd><kbd>↓</kbd> {t(locale, "home.keyChoose")}</span>
          <span><kbd>Enter</kbd> {t(locale, "home.keyOpen")}</span>
          <span><kbd>F2</kbd> {t(locale, "home.keyRename")}</span>
          <span><kbd>{t(locale, "shortcuts.deleteKey")}</kbd> {t(locale, "home.keyRemove")}</span>
        </p>
      {/if}

      {#if workspace.opening && !workspace.opening.id}
        <p class="opening" role="status">
          {t(locale, "home.opening")}
          <button type="button" class="ghost-btn" onclick={() => void home.cancelOpening()}>
            {t(locale, "common.cancel")}
          </button>
        </p>
      {/if}
    </div>

    {#if home.dropping}
      <div class="drop-hint" role="status">{t(locale, "home.drop")}</div>
    {/if}
  </main>
  {#if home.menu && menuFolder}
    <WorkspaceMenu folder={menuFolder} x={home.menu.x} y={home.menu.y} />
  {/if}
{/if}

<style>
  .home {
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
    justify-content: center;
    padding: 1.75rem 1.5rem 0;
  }

  .content {
    display: flex;
    flex-direction: column;
    width: min(980px, 100%);
    min-height: 0;
  }

  h1 {
    margin: 0;
    font-size: 1.45rem;
    font-weight: 600;
    letter-spacing: -0.025em;
  }

  .heading {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    min-height: 2.75rem;
    margin-bottom: 0.9rem;
    /* Lines up with the pictures of the rows. */
    padding: 0 0.6rem;
  }

  .heading h1 {
    margin-right: auto;
  }

  .heading button {
    flex: none;
  }

  .heading input {
    width: min(300px, 40%);
    border-radius: 999px;
    padding: 0.6rem 1rem;
  }

  .workspace-list {
    flex: 0 1 auto;
    min-height: 0;
    margin: 0;
    /* Room for the focus ring, which the scroll area would cut. */
    padding: 4px;
    overflow-y: auto;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
  }

  .no-matches {
    margin: 1rem 0.7rem;
    color: var(--muted);
  }

  .keys {
    flex: none;
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem 1.25rem;
    margin: auto 0 0;
    padding: 0.9rem 0.7rem 1rem;
    color: var(--muted);
    font-size: 0.78rem;
  }

  kbd {
    margin-right: 0.25rem;
    padding: 0.1rem 0.4rem;
    border: 1px solid var(--border-strong);
    border-radius: 6px;
    color: var(--text);
    font: inherit;
  }

  .job,
  .opening {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
    margin: 0 0 1rem;
    padding: 0.6rem 0.6rem 0.6rem 1rem;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    background: var(--surface);
    font-size: 0.88rem;
  }

  .job .ghost-btn,
  .opening .ghost-btn {
    padding: 0.4rem 0.9rem;
    font-size: 0.82rem;
  }

  .empty {
    margin: auto;
    padding-bottom: 4rem;
    max-width: 30rem;
    text-align: center;
  }

  .empty p {
    margin: 0.75rem 0 1.5rem;
    color: var(--muted);
    line-height: 1.55;
  }

  .empty-actions {
    display: flex;
    justify-content: center;
    gap: 0.75rem;
  }

  .drop-hint {
    position: absolute;
    inset: 0.75rem;
    z-index: 30;
    display: grid;
    place-items: center;
    border: 2px dashed var(--accent);
    border-radius: var(--radius-lg);
    background: rgba(7, 7, 8, 0.86);
    font-size: 1.1rem;
    font-weight: 600;
    pointer-events: none;
  }
</style>
