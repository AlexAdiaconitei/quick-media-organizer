<script lang="ts">
  import type { GalleryKind, GallerySort, GalleryStatus } from "../gallery";
  import { t, type Locale } from "../i18n";
  import { LARGEST_TILE, SMALLEST_TILE, type MediaBrowser } from "../state/mediaBrowser.svelte";
  import Select from "./Select.svelte";

  /// What a grid shows, in which order and how large.
  let {
    locale,
    browser,
    status = false,
  }: {
    locale: Locale;
    browser: MediaBrowser;
    /// Whether files can be pending or done here.
    status?: boolean;
  } = $props();

  const kinds: GalleryKind[] = ["all", "photos", "videos", "live"];
  const statuses: GalleryStatus[] = ["all", "pending", "processed"];
  const sorts: GallerySort[] = ["captured", "name", "modified", "size", "duration"];
  const options = <T extends string>(area: string, values: T[]) =>
    values.map((value) => ({ value, label: t(locale, `grid.${area}.${value}`) }));

  const direction = $derived(t(locale, browser.descending ? "grid.descending" : "grid.ascending"));
</script>

<div class="media-toolbar" role="toolbar" aria-label={t(locale, "grid.toolbar")}>
  <input
    class="search"
    type="search"
    placeholder={t(locale, "grid.search")}
    aria-label={t(locale, "grid.search")}
    bind:value={browser.query}
    bind:this={browser.searchField}
  />
  <Select
    value={browser.kind}
    options={options("kind", kinds)}
    ariaLabel={t(locale, "grid.kindLabel")}
    width="9.4rem"
    onchange={(kind) => (browser.kind = kind)}
  />
  {#if status}
    <Select
      value={browser.status}
      options={options("status", statuses)}
      ariaLabel={t(locale, "grid.statusLabel")}
      width="9.2rem"
      onchange={(next) => (browser.status = next)}
    />
  {/if}
  <div class="order">
    <Select
      value={browser.sort}
      options={options("sort", sorts)}
      ariaLabel={t(locale, "grid.sortLabel")}
      width="9.6rem"
      onchange={(sort) => browser.setSort(sort)}
    />
    <button
      type="button"
      class="ghost-btn direction"
      title={direction}
      aria-label={direction}
      onclick={() => browser.setSort(browser.sort, !browser.descending)}
    >
      <span aria-hidden="true">{browser.descending ? "↓" : "↑"}</span>
    </button>
  </div>
  <input
    class="tile-size"
    type="range"
    min={SMALLEST_TILE}
    max={LARGEST_TILE}
    step="10"
    title={t(locale, "grid.tileSize")}
    aria-label={t(locale, "grid.tileSize")}
    bind:value={browser.tileSize}
    onchange={() => browser.saveView()}
  />
</div>

<style>
  .media-toolbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
  }

  .search {
    flex: 1 1 9rem;
    width: auto;
    min-width: 8rem;
  }

  .order {
    display: flex;
    gap: 0.25rem;
  }

  .direction {
    width: 2.3rem;
    padding: 0;
  }

  .tile-size {
    flex: 0 1 7.5rem;
    width: 7.5rem;
    min-width: 5rem;
  }

  /* Next to other things it would take a row for itself. */
  @container (max-width: 40rem) {
    .tile-size {
      display: none;
    }
  }
</style>
