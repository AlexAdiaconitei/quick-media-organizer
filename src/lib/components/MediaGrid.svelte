<script lang="ts">
  import { untrack } from "svelte";

  import { formatSize } from "../batch";
  import { dayLabel } from "../gallery";
  import { GridLayout, tileWidthFor, type Place } from "../gridLayout";
  import { t, type Locale } from "../i18n";
  import { formatClock } from "../editor/time";
  import { browserAction } from "../keyboard/browser";
  import { hasModifier } from "../shortcuts";
  import type { MediaBrowser } from "../state/mediaBrowser.svelte";
  import type { MediaItem } from "../types";
  import Icon from "./Icon.svelte";
  import MediaThumbnail from "./MediaThumbnail.svelte";

  /// The files of a `MediaBrowser`. Only the ones near the screen exist. It
  /// scrolls with the panel it is in.
  let {
    locale,
    browser,
    toggling = false,
    disabled = false,
    demoMode = false,
    onOpen,
    onDragOut,
  }: {
    locale: Locale;
    browser: MediaBrowser;
    /// A click ticks a file instead of selecting only that one.
    toggling?: boolean;
    disabled?: boolean;
    demoMode?: boolean;
    onOpen?: (item: MediaItem) => void;
    /// The selection leaves with the pointer. Without this, dragging always
    /// draws a box.
    onDragOut?: (event: PointerEvent) => void;
  } = $props();

  const GAP = 10;
  const CAPTION_HEIGHT = 44;
  const HEADER_HEIGHT = 40;
  /// Less than this is a click with an unsteady hand.
  const DRAG_THRESHOLD = 5;

  const uid = $props.id();
  let grid = $state<HTMLElement | null>(null);
  let width = $state(0);
  let screen = $state({ width: window.innerWidth, height: window.innerHeight });
  /// The part of the grid on screen, from its own top.
  let top = $state(0);
  let bottom = $state(0);
  /// The selection box while it is being drawn.
  let box = $state.raw<Place | null>(null);

  const layout = $derived(
    new GridLayout({
      sections: browser.sections.map(({ count }) => count),
      width,
      minTileWidth: tileWidthFor(browser.tileSize, screen, {
        captionHeight: CAPTION_HEIGHT,
        gap: GAP,
      }),
      captionHeight: CAPTION_HEIGHT,
      gap: GAP,
      headerHeight: browser.sections[0]?.day == null ? 0 : HEADER_HEIGHT,
    }),
  );
  const shown = $derived(width > 0 ? layout.window(top, bottom) : []);
  const cursorAt = $derived(browser.positionOf(browser.cursor));
  const cursorExists = $derived(shown.some(({ start, end }) => cursorAt >= start && cursorAt < end));

  function scroller(): HTMLElement {
    let parent = grid?.parentElement;
    while (parent && !/auto|scroll/.test(getComputedStyle(parent).overflowY)) {
      parent = parent.parentElement;
    }
    return parent ?? document.documentElement;
  }

  /// The visible part of the panel, in the coordinates of the grid.
  function view() {
    const start = grid!.getBoundingClientRect().top;
    const panel = scroller().getBoundingClientRect();
    return { top: panel.top - start, height: panel.height };
  }

  function measure() {
    if (!grid) return;
    const visible = view();
    top = visible.top;
    bottom = visible.top + visible.height;
  }

  function onScroll() {
    if (!grid) return;
    measure();
    remember();
  }

  /// What is on screen, so that it stays there when everything around moves.
  function remember() {
    if (layout.count === 0 || width === 0) return;
    const index = layout.firstFrom(top);
    browser.anchor = { id: browser.shown[index].id, offset: layout.placeOf(index).top - top };
  }

  function reveal(index: number, center = false) {
    if (!grid || index < 0 || index >= layout.count) return;
    const place = layout.placeOf(index);
    const visible = view();
    const above = place.top - GAP - visible.top;
    const below = place.top + place.height + GAP - (visible.top + visible.height);
    if (center) scroller().scrollTop += above - (visible.height - place.height) / 2;
    // The first ones, with everything there is above them.
    else if (above < 0) scroller().scrollTop += place.top <= HEADER_HEIGHT ? -visible.top : above;
    else if (below > 0) scroller().scrollTop += below;
    measure();
  }

  /// The order and filters that were on screen the last time.
  let placed: string | null = null;

  function settle() {
    const { anchor, arrangement } = browser;
    const anchored = anchor ? browser.positionOf(anchor.id) : -1;
    if (placed === null ? anchor : placed === arrangement) {
      if (anchor && anchored >= 0) {
        scroller().scrollTop += layout.placeOf(anchored).top - anchor.offset - view().top;
      }
    } else if (cursorAt >= 0) {
      reveal(cursorAt, true);
    } else if (placed !== null && view().top > 0) {
      scroller().scrollTop -= view().top;
    }
    placed = arrangement;
    measure();
    remember();
  }

  $effect(() => {
    if (width === 0 || layout.count === 0) return;
    untrack(settle);
  });

  $effect(() => {
    browser.root = grid;
    browser.move = (step, options) => {
      if (layout.count === 0) return;
      const from = cursorAt;
      // Without a cursor, the first key only shows where it is.
      const to = from < 0 ? layout.firstFrom(top) : layout.step(from, step, bottom - top);
      browser.goTo(to, options);
      reveal(to);
    };
    return () => {
      browser.root = null;
      browser.move = () => {};
    };
  });

  function onkeydown(event: KeyboardEvent) {
    if (disabled) return;
    const action = browserAction(event, browser, { toggling });
    if (!action) return;
    event.preventDefault();
    action();
  }

  const indexOf = (target: EventTarget | null) => {
    const tile = (target as HTMLElement).closest<HTMLElement>("[data-index]");
    return tile ? Number(tile.dataset.index) : null;
  };

  function choose(index: number, event: MouseEvent) {
    if (toggling) {
      if (event.shiftKey) browser.toggleRange(index);
      else browser.toggle(index);
    } else if (event.shiftKey) browser.goTo(index, { extend: true, keep: hasModifier(event) });
    else if (hasModifier(event)) browser.toggle(index);
    else browser.goTo(index);
  }

  /// A click, or a box if the pointer moves before it is released.
  function onpointerdown(event: PointerEvent) {
    if (disabled || event.button !== 0 || !grid) return;
    const pressed = indexOf(event.target);
    const area = grid;
    const at = (x: number, y: number) => {
      const { left, top: start } = area.getBoundingClientRect();
      return { x: x - left, y: y - start };
    };
    const from = at(event.clientX, event.clientY);
    const base = hasModifier(event) || event.shiftKey ? browser.selected : new Set<string>();
    // Only what is already selected can be taken somewhere.
    const carries =
      !!onDragOut &&
      !toggling &&
      !hasModifier(event) &&
      !event.shiftKey &&
      pressed !== null &&
      browser.selected.has(browser.shown[pressed].id);
    let pointer = { x: event.clientX, y: event.clientY };
    let frame = 0;

    const draw = () => {
      const panel = scroller().getBoundingClientRect();
      // Past the edge, the list follows the pointer.
      const beyond =
        Math.min(0, pointer.y - panel.top - 8) + Math.max(0, pointer.y - panel.bottom + 8);
      if (beyond !== 0) scroller().scrollTop += Math.max(-40, Math.min(40, beyond / 3));
      const to = at(pointer.x, pointer.y);
      const next = {
        left: Math.min(from.x, to.x),
        top: Math.min(from.y, to.y),
        width: Math.abs(to.x - from.x),
        height: Math.abs(to.y - from.y),
      };
      if (
        box?.left !== next.left ||
        box.top !== next.top ||
        box.width !== next.width ||
        box.height !== next.height
      ) {
        box = next;
        browser.selectBox(layout.within(next), base);
      }
      frame = requestAnimationFrame(draw);
    };
    const move = (moved: PointerEvent) => {
      pointer = { x: moved.clientX, y: moved.clientY };
      const far = Math.hypot(moved.clientX - event.clientX, moved.clientY - event.clientY);
      if (frame !== 0 || far < DRAG_THRESHOLD) return;
      if (carries) {
        listening.abort();
        onDragOut?.(moved);
      } else draw();
    };
    const stop = (released: PointerEvent) => {
      listening.abort();
      const drawn = frame !== 0;
      cancelAnimationFrame(frame);
      box = null;
      if (drawn || released.type !== "pointerup") return;
      if (pressed !== null) choose(pressed, event);
      else if (!toggling && !hasModifier(event) && !event.shiftKey) browser.clearSelection();
    };
    const listening = new AbortController();
    const { signal } = listening;
    window.addEventListener("pointermove", move, { signal });
    window.addEventListener("pointerup", stop, { signal });
    window.addEventListener("pointercancel", stop, { signal });
  }

  function ondblclick(event: MouseEvent) {
    const index = indexOf(event.target);
    if (index !== null && !disabled) onOpen?.(browser.shown[index]);
  }
</script>

<!-- Scrolling does not bubble, but it can be captured from any ancestor. -->
<svelte:window
  onscrollcapture={onScroll}
  onresize={() => {
    screen = { width: window.innerWidth, height: window.innerHeight };
    measure();
  }}
/>

<div
  class="media-grid"
  role="listbox"
  aria-multiselectable="true"
  aria-label={t(locale, "grid.files")}
  aria-activedescendant={cursorExists ? `${uid}-${cursorAt}` : undefined}
  aria-disabled={disabled}
  tabindex="0"
  bind:this={grid}
  bind:clientWidth={width}
  style:height="{layout.height}px"
  {onkeydown}
  {onpointerdown}
  {ondblclick}
  ondragstart={(event) => event.preventDefault()}
>
  {#each shown as { section, top: sectionTop, start, end, offset } (browser.sections[section].day)}
    {@const { day, count } = browser.sections[section]}
    {@const label = day === null ? null : day ? dayLabel(locale, day) : t(locale, "grid.noDate")}
    <div role="group" aria-label={label}>
      {#if label}
        <div class="day" aria-hidden="true" style:transform="translateY({sectionTop}px)">
          {label} <span>{count}</span>
          <!-- Only a shortcut for the mouse: the keyboard has ranges. -->
          <button
            type="button"
            tabindex="-1"
            {disabled}
            title={t(locale, "grid.selectDay")}
            onpointerdown={(event) => event.stopPropagation()}
            ondblclick={(event) => event.stopPropagation()}
            onclick={() => browser.toggleSection(section)}
          >
            <Icon name={browser.isSectionSelected(section) ? "selectNone" : "selectAll"} size={16} />
          </button>
        </div>
      {/if}
      <div
        class="rows"
        style:transform="translateY({offset}px)"
        style:grid-template-columns="repeat({layout.columns}, minmax(0, 1fr))"
        style:grid-auto-rows="{layout.tileHeight}px"
        style:gap="{GAP}px"
      >
        {#each browser.shown.slice(start, end) as item, position (item.id)}
          {@const selected = browser.selected.has(item.id)}
          <div
            class="media-tile"
            class:selected
            class:cursor={browser.cursor === item.id}
            class:processed={browser.isProcessed(item)}
            role="option"
            id="{uid}-{start + position}"
            data-index={start + position}
            aria-selected={selected}
            aria-setsize={layout.count}
            aria-posinset={start + position + 1}
            title={item.paths[0]}
          >
            <!-- First what it is called: this is how it is read out. -->
            <span class="name">{item.file_name}</span>
            <span class="size">{formatSize(item.size_bytes)}</span>
            <span class="picture">
              <MediaThumbnail {locale} {item} {demoMode} />
              <span class="tick" aria-hidden="true">{#if selected}<Icon name="check" size={16} />{/if}</span>
              {#if item.is_video}
                <span class="badge">
                  {item.duration_ms ? formatClock(item.duration_ms) : t(locale, "grid.video")}
                </span>
              {:else if item.kind === "live_photo"}
                <span class="badge">{t(locale, "livePhoto")}</span>
              {/if}
              {#if browser.isProcessed(item)}
                <span class="badge done">{t(locale, "grid.processedMark")}</span>
              {/if}
            </span>
          </div>
        {/each}
      </div>
    </div>
  {/each}
  {#if box}
    <div
      class="box"
      style:transform="translate({box.left}px, {box.top}px)"
      style:width="{box.width}px"
      style:height="{box.height}px"
    ></div>
  {/if}
</div>

<style>
  .media-grid {
    position: relative;
    /* Its height is that of every file: the panel scrolls, it does not shrink. */
    flex: none;
    /* Everything inside is placed without changing the height of the panel. */
    overflow: clip;
    overflow-clip-margin: 6px;
    /* It keeps its own place. */
    overflow-anchor: none;
    outline: none;
    user-select: none;
    touch-action: pan-y;
  }

  .day,
  .rows,
  .box {
    position: absolute;
    top: 0;
    left: 0;
  }

  .day {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 40px;
    padding: 8px 2px 0;
    font-size: var(--size-md);
    font-weight: 600;
    white-space: nowrap;
  }

  .day span {
    font-size: var(--size-xs);
    font-weight: 400;
    color: var(--muted);
  }

  .day button {
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--muted);
  }

  .day button:hover:not(:disabled) {
    background: var(--surface-hover);
    color: var(--text);
  }

  .rows {
    display: grid;
    width: 100%;
  }

  .media-tile {
    display: flex;
    flex-direction: column;
    min-width: 0;
    border-radius: var(--radius);
    cursor: default;
  }

  .picture {
    position: relative;
    order: -1;
    flex: 1 1 0;
    min-height: 0;
    overflow: hidden;
    border-radius: var(--radius);
    background: var(--surface);
  }

  .media-tile:hover .picture {
    background: var(--surface-hover);
  }

  .selected .picture {
    box-shadow: 0 0 0 2px var(--accent-strong);
  }

  .media-grid:focus-visible .cursor .picture {
    outline: 2px solid var(--focus);
    outline-offset: 3px;
  }

  /* The ring is on a file. Until there is one, or while it is out of sight, on
     the first thing there is to see. */
  .media-grid:focus-visible:not([aria-activedescendant]) {
    box-shadow: inset 0 2px 0 var(--focus);
  }

  .processed:not(.selected) .picture :global(img) {
    opacity: 0.55;
  }

  .tick {
    position: absolute;
    top: 6px;
    left: 6px;
    display: none;
    place-items: center;
    width: 20px;
    height: 20px;
    border-radius: 50%;
    border: 1.5px solid var(--accent);
    background: var(--veil);
    font-size: var(--size-xs);
    font-weight: 700;
    line-height: 1;
    color: var(--ink);
  }

  .media-tile:hover .tick,
  .selected .tick {
    display: grid;
  }

  .selected .tick {
    background: var(--accent-strong);
  }

  .badge {
    position: absolute;
    right: 5px;
    bottom: 5px;
    padding: 1px 6px;
    border-radius: 4px;
    background: var(--veil);
    font-size: var(--size-xs);
    font-variant-numeric: tabular-nums;
  }

  .badge.done {
    right: auto;
    left: 5px;
  }

  .name,
  .size {
    flex: none;
    padding: 0 2px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .name {
    height: 22px;
    padding-top: 5px;
    font-size: var(--size-sm);
    line-height: 17px;
  }

  .size {
    height: 22px;
    font-size: var(--size-xs);
    line-height: 16px;
    color: var(--muted);
  }

  .box {
    border: 1px solid var(--accent-strong);
    border-radius: 3px;
    background: var(--surface-hover);
    pointer-events: none;
  }
</style>
