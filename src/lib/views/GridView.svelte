<script lang="ts">
  import { formatSize } from "../batch";
  import MediaGrid from "../components/MediaGrid.svelte";
  import MediaToolbar from "../components/MediaToolbar.svelte";
  import { format, t } from "../i18n";
  import { getApp } from "../state/app.svelte";

  const app = getApp();
  const { gallery, preferences, workspace } = app;
  const { browser } = gallery;

  const locale = $derived(preferences.locale);
  const selectedBytes = $derived(
    browser.selectedItems.reduce((sum, item) => sum + item.size_bytes, 0),
  );

  $effect(() => {
    // Whatever replaced it may have changed any file: a job, or the dates.
    void workspace.data;
    void gallery.refresh();
  });

  $effect(() => {
    // The files arrive after the view, which left the keyboard nowhere.
    const inside = document.activeElement?.closest(".grid-view");
    if (browser.root && !inside && !app.covered) app.focusMain();
  });
</script>

<section class="grid-view" aria-label={t(locale, "grid.title")}>
  <div class="tools"><MediaToolbar {locale} {browser} status /></div>

  <div class="files">
    {#if browser.shown.length > 0}
      <MediaGrid {locale} {browser} onOpen={(item) => void app.review(item)} />
    {:else if gallery.loaded}
      <div class="nothing">
        <p>{t(locale, browser.items.length > 0 ? "grid.noMatches" : "emptyQueue")}</p>
        {#if browser.filtered}
          <button type="button" class="ghost-btn" onclick={() => browser.clearFilters()}>
            {t(locale, "grid.clearFilters")}
          </button>
        {/if}
      </div>
    {/if}
  </div>

  <footer>
    <span role="status">
      {#if browser.selectedItems.length > 0}
        {format(locale, "grid.selected", {
          count: browser.selectedItems.length,
          size: formatSize(selectedBytes),
        })}
        {#if browser.selectedOutOfSight > 0}
          {format(locale, "grid.outOfSight", { count: browser.selectedOutOfSight })}
        {/if}
      {:else}
        {format(locale, browser.filtered ? "grid.someShown" : "grid.allShown", {
          shown: browser.shown.length,
          total: browser.items.length,
        })}
      {/if}
    </span>
    <button
      type="button"
      class="ghost-btn"
      disabled={browser.shown.length === 0}
      onclick={() => browser.selectShown()}
    >
      {t(locale, "grid.selectAll")}
    </button>
    <button
      type="button"
      class="ghost-btn"
      disabled={browser.selectedItems.length === 0}
      onclick={() => browser.clearSelection()}
    >
      {t(locale, "grid.selectNone")}
    </button>
    {#if browser.cursorItem?.is_video}
      <button
        type="button"
        class="ghost-btn"
        title="E"
        onclick={() => app.editFromGrid(browser.cursorItem)}
      >
        {t(locale, "grid.edit")}
      </button>
    {/if}
    <button
      type="button"
      class="primary-btn"
      title="Enter"
      disabled={!browser.cursorItem}
      onclick={() => void app.review(browser.cursorItem)}
    >
      {t(locale, "grid.review")}
    </button>
  </footer>
</section>

<style>
  .grid-view {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .tools {
    padding: 0.6rem 1.25rem;
    border-bottom: 1px solid var(--border);
  }

  .files {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 0.75rem 1.25rem;
  }

  .nothing {
    display: grid;
    place-content: center;
    justify-items: center;
    gap: 0.5rem;
    height: 100%;
    color: var(--muted);
  }

  footer {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    padding: 0.5rem 1.25rem;
    border-top: 1px solid var(--border);
  }

  footer span {
    flex: 1;
    min-width: 0;
    font-size: 0.82rem;
    color: var(--muted);
  }

  footer button {
    padding: 0.4rem 0.85rem;
    font-size: 0.82rem;
  }
</style>
