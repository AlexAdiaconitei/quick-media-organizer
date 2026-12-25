<script lang="ts">
  import { tick } from "svelte";
  import { SvelteSet } from "svelte/reactivity";

  import Icon from "./Icon.svelte";
  import { folderRows, type FolderRow } from "../folderTree";
  import { format, t, type Locale } from "../i18n";
  import { hasModifier } from "../shortcuts";
  import type { FileDrag } from "../state/organizer.svelte";

  /// Where files can go. A click, Enter or dropping files on a folder moves
  /// them there.
  let {
    locale,
    favorites,
    recent,
    existing,
    count,
    drag,
    onMove,
    onFavorite,
    onLeave,
  }: {
    locale: Locale;
    favorites: string[];
    recent: string[];
    existing: string[];
    /// How many files are selected. Without any, a folder only opens.
    count: number;
    drag: FileDrag | null;
    onMove: (folder: string) => void;
    onFavorite: (folder: string) => void;
    onLeave: () => void;
  } = $props();

  /// Holding files over a folder opens it.
  const OPEN_DELAY = 600;
  /// Near an edge, the list moves.
  const EDGE = 28;

  const uid = $props.id();
  const closed = new SvelteSet<string>();
  const opened = new SvelteSet<string>();
  let panel = $state<HTMLElement | null>(null);
  let current = $state("favorites");

  const rows = $derived(folderRows({ favorites, recent, existing, closed, opened }));
  /// The row may be gone. Something has to take the focus.
  const focusable = $derived(rows.some(({ id }) => id === current) ? current : rows[0].id);

  const titles = {
    favorites: "folderPicker.favorites",
    recent: "folderPicker.recent",
    all: "bulk.allFolders",
  };
  const label = (row: FolderRow) => (row.folder ? row.name : t(locale, titles[row.group]));
  const isFavorite = (row: FolderRow) => !!row.folder && favorites.includes(row.folder);

  function describe(row: FolderRow): string {
    if (!row.folder) return label(row);
    return [
      row.folder,
      row.digit === null ? null : format(locale, "bulk.keyOf", { key: row.digit }),
      isFavorite(row) && row.group !== "favorites" ? t(locale, "bulk.isFavorite") : null,
    ]
      .filter(Boolean)
      .join(", ");
  }

  function setOpen(row: FolderRow, open: boolean) {
    if (row.open === null || row.open === open) return;
    if (row.folder) {
      if (open) opened.add(row.id);
      else opened.delete(row.id);
    } else if (open) closed.delete(row.id);
    else closed.add(row.id);
  }

  async function focusRow(row: FolderRow | undefined) {
    if (!row) return;
    current = row.id;
    await tick();
    document.getElementById(`${uid}-${row.id}`)?.focus();
  }

  function activate(row: FolderRow) {
    if (row.folder && count > 0) onMove(row.folder);
    else setOpen(row, !row.open);
  }

  function onkeydown(event: KeyboardEvent) {
    if (hasModifier(event) || event.altKey) return;
    const at = rows.findIndex(({ id }) => id === focusable);
    const row = rows[at];
    const parent = () => rows.slice(0, at).findLast(({ level }) => level < row.level);
    const actions: Record<string, () => unknown> = {
      ArrowDown: () => focusRow(rows[at + 1]),
      ArrowUp: () => focusRow(rows[at - 1]),
      Home: () => focusRow(rows[0]),
      End: () => focusRow(rows.at(-1)),
      ArrowRight: () => (row.open ? focusRow(rows[at + 1]) : setOpen(row, true)),
      ArrowLeft: () => (row.open ? setOpen(row, false) : focusRow(parent())),
      Enter: () => !event.repeat && activate(row),
      " ": () => !event.repeat && row.open !== null && setOpen(row, !row.open),
      f: () => !event.repeat && row.folder && onFavorite(row.folder),
      Escape: onLeave,
    };
    const action = actions[event.key.length === 1 ? event.key.toLowerCase() : event.key];
    if (!action) return;
    event.preventDefault();
    action();
  }

  const over = $derived(drag?.folder ?? null);

  $effect(() => {
    if (!over) return;
    const row = rows.find(({ folder, group }) => folder === over && group === "all");
    if (row?.open !== false) return;
    const opening = setTimeout(() => setOpen(row, true), OPEN_DELAY);
    return () => clearTimeout(opening);
  });

  /// -1, 0 or 1.
  const pull = $derived.by(() => {
    if (!drag || !panel) return 0;
    const box = panel.getBoundingClientRect();
    if (drag.x < box.left || drag.x > box.right) return 0;
    return drag.y < box.top + EDGE ? -1 : drag.y > box.bottom - EDGE ? 1 : 0;
  });

  $effect(() => {
    if (pull === 0) return;
    const scrolling = setInterval(() => panel?.scrollBy(0, pull * 8), 16);
    return () => clearInterval(scrolling);
  });
</script>

<aside class="folder-panel" class:receiving={!!drag} aria-label={t(locale, "bulk.folders")}>
  <div
    class="tree"
    role="tree"
    tabindex="-1"
    aria-label={t(locale, "bulk.folders")}
    aria-describedby="{uid}-hint"
    bind:this={panel}
    {onkeydown}
  >
    {#each rows as row (row.id)}
      <!-- The keys are those of the tree. -->
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <div
        id="{uid}-{row.id}"
        class="row"
        class:title={!row.folder}
        class:over={!!row.folder && row.folder === over}
        role="treeitem"
        aria-level={row.level}
        aria-expanded={row.open ?? undefined}
        aria-selected={row.id === focusable}
        aria-label={describe(row)}
        tabindex={row.id === focusable ? 0 : -1}
        title={row.folder ?? undefined}
        data-folder={row.folder ?? undefined}
        style:--level={row.level}
        onfocus={() => (current = row.id)}
        onclick={() => activate(row)}
      >
        {#if row.open !== null}
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <span
            class="arrow"
            class:open={row.open}
            aria-hidden="true"
            onclick={(event) => {
              event.stopPropagation();
              setOpen(row, !row.open);
            }}
          >
            <Icon name="right" size={16} />
          </span>
        {:else}
          <span class="no-arrow"></span>
        {/if}
        <Icon
          name={row.folder ? "folder" : row.group === "all" ? "drive" : row.group === "recent" ? "clock" : "star"}
          size={16}
        />
        <span class="label">{label(row)}</span>
        {#if row.digit !== null}<kbd aria-hidden="true" data-key={row.digit}></kbd>{/if}
        {#if row.folder}
          <button
            type="button"
            class="star"
            class:on={isFavorite(row)}
            tabindex="-1"
            aria-hidden="true"
            title={t(locale, isFavorite(row) ? "bulk.removeFavorite" : "bulk.addFavorite")}
            onclick={(event) => {
              event.stopPropagation();
              if (row.folder) onFavorite(row.folder);
            }}
          >
            <Icon name="star" size={16} filled={isFavorite(row)} />
          </button>
        {/if}
      </div>
      {#if row.id === "favorites" && row.open === null}
        <p class="empty">{t(locale, "bulk.noFavorites")}</p>
      {/if}
    {/each}
  </div>
  <p class="hint" id="{uid}-hint">
    {count > 0 ? t(locale, "bulk.panelHint") : t(locale, "bulk.panelIdle")}
  </p>
</aside>

<style>
  .folder-panel {
    display: flex;
    flex-direction: column;
    flex: 0 0 clamp(190px, 21vw, 270px);
    min-width: 0;
    border-right: 1px solid var(--border);
  }

  .receiving {
    background: var(--surface);
  }

  .tree {
    flex: 1;
    min-height: 0;
    padding: 6px;
    overflow-y: auto;
  }

  .row {
    display: flex;
    align-items: center;
    gap: 4px;
    min-height: 28px;
    padding: 0 4px 0 calc((var(--level) - 1) * 12px);
    border-radius: var(--radius-sm);
    font-size: var(--size-sm);
    cursor: pointer;
    user-select: none;
  }

  /* Drawn, not written: the name of the row says it in words. */
  kbd::before {
    content: attr(data-key);
  }

  .row:hover {
    background: var(--surface-hover);
  }

  .row:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }

  .row.over {
    background: var(--accent-strong);
    color: var(--ink);
  }

  .title {
    margin-top: 6px;
    font-size: var(--size-xs);
    font-weight: 600;
    color: var(--muted);
  }

  .arrow,
  .no-arrow {
    flex: none;
    width: 18px;
    height: 24px;
  }

  .arrow {
    display: grid;
    place-items: center;
  }

  .arrow :global(.icon) {
    transition: transform var(--fast);
  }

  .arrow.open :global(.icon) {
    transform: rotate(90deg);
  }

  .label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  kbd {
    flex: none;
  }

  .star {
    display: grid;
    place-items: center;
    flex: none;
    width: 24px;
    height: 24px;
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
    opacity: 0;
    cursor: pointer;
  }

  .star.on {
    opacity: 1;
  }

  .row:hover .star,
  .row:focus-visible .star {
    opacity: 1;
  }

  .empty,
  .hint {
    margin: 0;
    font-size: var(--size-xs);
    line-height: 1.35;
    color: var(--muted);
  }

  .empty {
    padding: 2px 8px 4px 24px;
  }

  .hint {
    padding: 8px 12px;
    border-top: 1px solid var(--border);
  }
</style>
