<script lang="ts">
  import { formatSize } from "../batch";
  import EmptyState from "../components/EmptyState.svelte";
  import FolderPanel from "../components/FolderPanel.svelte";
  import MediaGrid from "../components/MediaGrid.svelte";
  import MediaToolbar from "../components/MediaToolbar.svelte";
  import { format, t } from "../i18n";
  import { modLabel } from "../shortcuts";
  import { getApp } from "../state/app.svelte";

  const app = getApp();
  const { gallery, organizer, preferences, workspace } = app;
  const { browser } = gallery;

  const locale = $derived(preferences.locale);
  const count = $derived(organizer.targets.length);
  const idle = $derived(workspace.idle);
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

{#snippet clearFilters()}
  <button type="button" class="ghost-btn" onclick={() => browser.clearFilters()}>
    {t(locale, "grid.clearFilters")}
  </button>
{/snippet}

<section class="grid-view" aria-label={t(locale, "grid.title")}>
  <div class="tools"><MediaToolbar {locale} {browser} status /></div>

  <div class="body">
    {#if organizer.panelOpen}
      <FolderPanel
        {locale}
        favorites={workspace.data.favorite_folders}
        recent={workspace.data.recent_folders}
        existing={workspace.data.existing_subfolders}
        count={browser.selectedItems.length}
        drag={organizer.drag}
        onMove={(folder) => void organizer.moveTo(folder)}
        onFavorite={(folder) => void workspace.toggleFavorite(folder)}
        onLeave={app.focusMain}
      />
    {/if}
    <div class="files">
      {#if browser.shown.length > 0}
        <MediaGrid {locale} {browser} onOpen={(item) => void app.review(item)}
          onDragOut={organizer.startDrag}
        />
      {:else if gallery.loaded}
        <EmptyState
          text={t(locale, browser.items.length > 0 ? "grid.noMatches" : "emptyQueue")}
          children={browser.filtered ? clearFilters : undefined}
        />
      {/if}
    </div>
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
    <button
      type="button"
      class="ghost-btn"
      aria-pressed={organizer.panelOpen}
      onclick={organizer.togglePanel}
    >
      {t(locale, "bulk.folders")}
    </button>
    <span class="gap"></span>
    <button
      type="button"
      class="ghost-btn"
      title="M"
      disabled={count === 0 || !idle}
      onclick={organizer.chooseFolder}
    >
      {t(locale, "bulk.chooseFolder")}
    </button>
    <button
      type="button"
      class="ghost-btn"
      title="F2"
      disabled={count === 0 || !idle}
      onclick={organizer.openRename}
    >
      {t(locale, "bulk.renameAction")}
    </button>
    <button
      type="button"
      class="ghost-btn"
      title={t(locale, "shortcuts.deleteKey")}
      disabled={count === 0 || !idle}
      onclick={() => void organizer.trash()}
    >
      {t(locale, "bulk.trash")}
    </button>
    <button
      type="button"
      class="ghost-btn"
      title={modLabel("B")}
      disabled={count === 0}
      onclick={app.optimizeTargets}
    >
      {t(locale, "bulk.optimize")}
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

  {#if organizer.drag}
    <div
      class="carried"
      class:over={!!organizer.drag.folder}
      style:transform="translate({organizer.drag.x + 14}px, {organizer.drag.y + 14}px)"
    >
      {format(locale, organizer.drag.count === 1 ? "bulk.move" : "bulk.moveMany", {
        count: organizer.drag.count,
      })}
      {#if organizer.drag.folder}→ {organizer.drag.folder}{/if}
    </div>
  {/if}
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

  .body {
    flex: 1;
    display: flex;
    min-height: 0;
  }

  .files {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-width: 0;
    overflow-y: auto;
    padding: 0.75rem 1.25rem;
  }

  .carried {
    position: fixed;
    top: 0;
    left: 0;
    z-index: 60;
    max-width: 20rem;
    padding: 0.35rem 0.7rem;
    overflow: hidden;
    border-radius: 999px;
    border: 1px solid var(--border-strong);
    background: var(--surface);
    box-shadow: var(--shadow);
    font-size: 0.8rem;
    text-overflow: ellipsis;
    white-space: nowrap;
    pointer-events: none;
  }

  .carried.over {
    background: var(--accent-strong);
    color: #111;
  }

  footer {
    display: flex;
    align-items: center;
    gap: 0.35rem;
    padding: 0.5rem 1.25rem;
    border-top: 1px solid var(--border);
  }

  footer [role="status"] {
    flex: 1;
    min-width: 5.5rem;
    font-size: 0.8rem;
    line-height: 1.25;
    color: var(--muted);
  }

  /* What is done with the files, apart from choosing them. */
  .gap {
    width: 0.5rem;
  }

  footer button {
    flex: none;
    padding: 0.4rem 0.65rem;
    font-size: 0.82rem;
  }
</style>
