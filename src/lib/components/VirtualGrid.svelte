<script lang="ts" generics="Item">
  import type { Snippet } from "svelte";
  import { gridWindow } from "../gridWindow";

  /// A grid of equal tiles that only creates the ones near the screen. It
  /// scrolls with the page or the panel it is in.
  let {
    items,
    key,
    minTileWidth,
    tileHeight,
    gap = 10,
    tile,
  }: {
    items: Item[];
    key: (item: Item) => string;
    minTileWidth: number;
    tileHeight: number;
    gap?: number;
    tile: Snippet<[item: Item, index: number]>;
  } = $props();

  let grid = $state<HTMLElement | null>(null);
  let width = $state(0);
  /// The part of the grid on screen, from its own top.
  let top = $state(0);
  let bottom = $state(0);

  const shown = $derived(
    gridWindow({ count: items.length, width, minTileWidth, tileHeight, gap }, top, bottom),
  );

  function measure() {
    if (!grid) return;
    const start = grid.getBoundingClientRect().top;
    top = -start;
    bottom = window.innerHeight - start;
  }

  $effect(() => {
    // Also when the list changes: what is above may have moved the grid.
    void items.length;
    void width;
    measure();
  });
</script>

<!-- Scrolling does not bubble, but it can be captured from any ancestor. -->
<svelte:window onscrollcapture={measure} onresize={measure} />

<div class="virtual-grid" bind:this={grid} bind:clientWidth={width} style:height="{shown.height}px">
  <div
    class="rows"
    style:transform="translateY({shown.offset}px)"
    style:grid-template-columns="repeat({shown.columns}, minmax(0, 1fr))"
    style:grid-auto-rows="{tileHeight}px"
    style:gap="{gap}px"
  >
    {#each items.slice(shown.start, shown.end) as item, position (key(item))}
      {@render tile(item, shown.start + position)}
    {/each}
  </div>
</div>

<style>
  .virtual-grid {
    /* The rows are moved without changing the height of the panel. */
    overflow: clip;
  }

  .rows {
    display: grid;
  }
</style>
