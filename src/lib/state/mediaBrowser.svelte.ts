import {
  filterGallery,
  gallerySections,
  sortGallery,
  type GalleryKind,
  type GallerySort,
  type GalleryStatus,
} from "../gallery";
import type { GridStep } from "../gridLayout";
import type { MediaItem } from "../types";

const VIEW_KEY = "qmo-gallery-view";
const SORTS: GallerySort[] = ["captured", "name", "modified", "size", "duration"];

export const SMALLEST_TILE = 110;
export const LARGEST_TILE = 290;

/// A list of files to look at in any order and choose from.
///
/// Files are always named by `id`, never by position: filtering or sorting
/// changes what is shown, and never which files are selected or where the
/// cursor is.
export class MediaBrowser {
  items = $state.raw<readonly MediaItem[]>([]);
  kind = $state<GalleryKind>("all");
  status = $state<GalleryStatus>("all");
  query = $state("");
  sort = $state<GallerySort>("captured");
  descending = $state(false);
  tileSize = $state(160);
  selected = $state.raw<ReadonlySet<string>>(new Set());
  /// The file that the keyboard is on.
  cursor = $state<string | null>(null);
  /// The element with the files, while it is on screen.
  root = $state.raw<HTMLElement | null>(null);
  searchField = $state.raw<HTMLElement | null>(null);
  /// Moves the cursor as a key would. Only the grid on screen knows where each
  /// file is.
  move: (step: GridStep, options?: { extend?: boolean; keep?: boolean }) => void = () => {};

  #processed = $state.raw<ReadonlySet<string>>(new Set());

  readonly shown = $derived.by(() => {
    const { kind, status, query } = this;
    const kept = filterGallery(this.items, { kind, status, query }, this.isProcessed);
    return sortGallery(kept, this.sort, this.descending);
  });
  readonly sections = $derived(gallerySections(this.shown, this.sort));
  readonly #positions = $derived(new Map(this.shown.map((item, index) => [item.id, index])));
  readonly selectedItems = $derived(this.items.filter((item) => this.selected.has(item.id)));
  /// Selected files that the filter leaves out. They still count.
  readonly selectedOutOfSight = $derived(
    this.selectedItems.filter((item) => !this.#positions.has(item.id)).length,
  );
  /// Null while the filter leaves it out: no key acts on a file out of sight.
  readonly cursorItem = $derived(this.shown[this.positionOf(this.cursor)] ?? null);
  readonly filtered = $derived(
    this.kind !== "all" || this.status !== "all" || this.query.trim() !== "",
  );
  /// Another value whenever the user asks for another list.
  readonly arrangement = $derived(
    [this.kind, this.status, this.query, this.sort, this.descending].join("|"),
  );

  /// What was on screen, to go back to it.
  anchor: { id: string; offset: number } | null = null;
  /// Where a range starts.
  #rangeFrom: string | null = null;

  /// `remember` keeps the order and the size of the tiles from one day to the
  /// next.
  constructor({ remember = false } = {}) {
    if (remember) this.#restoreView();
  }

  isProcessed = (item: MediaItem): boolean => this.#processed.has(item.id);

  /// -1 when it is not on the list as it is shown.
  positionOf(id: string | null): number {
    return (id === null ? undefined : this.#positions.get(id)) ?? -1;
  }

  /// A new version of the list. What is no longer on it cannot be selected.
  show(items: readonly MediaItem[], { processed = [] as string[], selected = this.selected } = {}) {
    const ids = new Set(items.map((item) => item.id));
    this.items = items;
    this.#processed = new Set(processed);
    this.selected = new Set([...selected].filter((id) => ids.has(id)));
    if (this.cursor !== null && !ids.has(this.cursor)) this.cursor = null;
  }

  clearFilters() {
    this.kind = "all";
    this.status = "all";
    this.query = "";
  }

  setSort(sort: GallerySort, descending = this.descending) {
    this.sort = sort;
    this.descending = descending;
    this.saveView();
  }

  /// Puts the cursor on a file, and by default selects only that one.
  goTo(index: number, { extend = false, keep = false } = {}) {
    const item = this.shown[index];
    if (!item) return;
    // The range starts where the cursor was.
    this.#rangeFrom ??= this.cursor;
    this.cursor = item.id;
    if (extend) {
      this.selected = new Set([...(keep ? this.selected : []), ...this.#rangeTo(index)]);
      return;
    }
    this.#rangeFrom = item.id;
    if (!keep) this.selected = new Set([item.id]);
  }

  toggle(index: number) {
    const item = this.shown[index];
    if (!item) return;
    const next = new Set(this.selected);
    if (!next.delete(item.id)) next.add(item.id);
    this.selected = next;
    this.cursor = item.id;
    this.#rangeFrom = item.id;
  }

  /// Does to the whole range what a click would do to its last file.
  toggleRange(index: number) {
    const item = this.shown[index];
    if (!item) return;
    const adds = !this.selected.has(item.id);
    const next = new Set(this.selected);
    for (const id of this.#rangeTo(index)) {
      if (adds) next.add(id);
      else next.delete(id);
    }
    this.selected = next;
    this.cursor = item.id;
    this.#rangeFrom = item.id;
  }

  #rangeTo(index: number): string[] {
    const from = this.positionOf(this.#rangeFrom);
    const [first, last] = from < 0 ? [index, index] : [Math.min(from, index), Math.max(from, index)];
    return this.shown.slice(first, last + 1).map((item) => item.id);
  }

  /// Adds the files in sight, or only those that `matches` accepts.
  selectShown(matches: (item: MediaItem) => boolean = () => true) {
    const ids = this.shown.filter(matches).map((item) => item.id);
    this.selected = new Set([...this.selected, ...ids]);
  }

  isSectionSelected(section: number): boolean {
    return this.#idsOf(section).every((id) => this.selected.has(id));
  }

  /// Ticks a whole day, or takes it out if it is already in.
  toggleSection(section: number) {
    const ids = this.#idsOf(section);
    const next = new Set(this.selected);
    const removes = ids.every((id) => next.has(id));
    for (const id of ids) {
      if (removes) next.delete(id);
      else next.add(id);
    }
    this.selected = next;
  }

  #idsOf(section: number): string[] {
    const start = this.sections.slice(0, section).reduce((sum, { count }) => sum + count, 0);
    const { count } = this.sections[section];
    return this.shown.slice(start, start + count).map((item) => item.id);
  }

  /// `base` is what stays selected whatever the box touches.
  selectBox(indexes: number[], base: ReadonlySet<string>) {
    const touched = indexes.map((index) => this.shown[index].id);
    this.selected = new Set([...base, ...touched]);
    this.cursor = touched[0] ?? this.cursor;
    this.#rangeFrom = this.cursor;
  }

  clearSelection() {
    this.selected = new Set();
  }

  saveView() {
    const { sort, descending, tileSize } = this;
    localStorage.setItem(VIEW_KEY, JSON.stringify({ sort, descending, tileSize }));
  }

  #restoreView() {
    try {
      const view = JSON.parse(localStorage.getItem(VIEW_KEY) ?? "{}");
      if (SORTS.includes(view.sort)) this.sort = view.sort;
      this.descending = view.descending === true;
      if (view.tileSize >= SMALLEST_TILE && view.tileSize <= LARGEST_TILE) {
        this.tileSize = view.tileSize;
      }
    } catch {
      // Whatever is there, the defaults are fine.
    }
  }
}
