<script lang="ts">
  import { formatSize } from "../batch";
  import EmptyState from "../components/EmptyState.svelte";
  import FolderPanel from "../components/FolderPanel.svelte";
  import Icon from "../components/Icon.svelte";
  import MediaGrid from "../components/MediaGrid.svelte";
  import MediaToolbar from "../components/MediaToolbar.svelte";
  import type { IconName } from "../components/icons";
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
    <Icon name="close" />
    {t(locale, "grid.clearFilters")}
  </button>
{/snippet}

{#snippet tool(label: string, icon: IconName, key: string, disabled: boolean, run: () => void)}
  <button
    type="button"
    class="icon-btn"
    aria-label={t(locale, label)}
    title="{t(locale, label)} ({key})"
    {disabled}
    onclick={run}
  >
    <Icon name={icon} />
  </button>
{/snippet}

<!-- In a narrow window only its icon stays. -->
{#snippet act(label: string, icon: IconName, key: string, disabled: boolean, run: () => void)}
  <button
    type="button"
    class="ghost-btn"
    aria-label={t(locale, label)}
    title="{t(locale, label)} ({key})"
    {disabled}
    onclick={run}
  >
    <Icon name={icon} />
    <span class="act-text">{t(locale, label)}</span>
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
          icon="photoVideo"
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
    {@render tool("grid.selectAll", "selectAll", modLabel("A"), browser.shown.length === 0, () =>
      browser.selectShown(),
    )}
    {@render tool("grid.selectNone", "selectNone", "Esc", browser.selectedItems.length === 0, () =>
      browser.clearSelection(),
    )}
    <button
      type="button"
      class="icon-btn"
      aria-label={t(locale, "bulk.folders")}
      title={t(locale, "bulk.folders")}
      aria-pressed={organizer.panelOpen}
      onclick={organizer.togglePanel}
    >
      <Icon name="folder" />
    </button>
    <span class="gap"></span>
    {@render act("bulk.chooseFolder", "folderMove", "M", count === 0 || !idle, organizer.chooseFolder)}
    {@render act("bulk.renameAction", "pencil", "F2", count === 0 || !idle, organizer.openRename)}
    {@render act("bulk.trash", "trash", t(locale, "shortcuts.deleteKey"), count === 0 || !idle, () =>
      void organizer.trash(),
    )}
    {@render act("bulk.optimize", "optimize", modLabel("B"), count === 0, app.optimizeTargets)}
    {#if browser.cursorItem?.is_video}
      {@render act("grid.edit", "cut", "E", false, () => app.editFromGrid(browser.cursorItem))}
    {/if}
    <button
      type="button"
      class="primary-btn"
      title="{t(locale, 'grid.review')} (Enter)"
      disabled={!browser.cursorItem}
      onclick={() => void app.review(browser.cursorItem)}
    >
      <Icon name="photo" />
      {t(locale, "grid.review")}
    </button>
  </footer>

  {#if organizer.drag}
    <div
      class="carried"
      class:over={!!organizer.drag.folder}
      style:transform="translate({organizer.drag.x + 14}px, {organizer.drag.y + 14}px)"
    >
      <Icon name={organizer.drag.folder ? "folderMove" : "copy"} size={16} />
      {format(locale, organizer.drag.count === 1 ? "bulk.move" : "bulk.moveMany", {
        count: organizer.drag.count,
      })}
      {#if organizer.drag.folder}<Icon name="right" size={16} />{organizer.drag.folder}{/if}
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
    padding: 8px 16px;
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
    padding: 12px 16px;
  }

  .carried {
    position: fixed;
    top: 0;
    left: 0;
    z-index: 60;
    max-width: 20rem;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 12px;
    overflow: hidden;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
    font-size: var(--size-sm);
    text-overflow: ellipsis;
    white-space: nowrap;
    pointer-events: none;
  }

  .carried.over {
    background: var(--accent-strong);
    color: var(--ink);
  }

  footer {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 8px 16px;
    border-top: 1px solid var(--border);
  }

  footer [role="status"] {
    flex: 1;
    min-width: 5.5rem;
    font-size: var(--size-sm);
    line-height: 1.25;
    color: var(--muted);
  }

  /* What is done with the files, apart from choosing them. */
  .gap {
    width: 0.5rem;
  }

  footer button {
    flex: none;
  }

  @media (max-width: 1100px) {
    .act-text {
      display: none;
    }

    footer .ghost-btn {
      width: var(--control-h);
      padding: 0;
    }
  }
</style>
