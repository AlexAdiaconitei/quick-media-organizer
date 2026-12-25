export interface GridOptions {
  /// How many items each section has, in order.
  sections: readonly number[];
  /// Of the grid, without scrollbar.
  width: number;
  minTileWidth: number;
  /// Of the text under each picture.
  captionHeight: number;
  gap: number;
  /// Above every section. Zero when they have none.
  headerHeight: number;
}

export interface Place {
  left: number;
  top: number;
  width: number;
  height: number;
}

/// The part of a section that has to exist: its items from `start` up to, but
/// not including, `end`.
export interface SectionWindow {
  section: number;
  /// Where its header goes.
  top: number;
  start: number;
  end: number;
  /// Where the first of those items goes.
  offset: number;
}

export type GridStep =
  | "previous"
  | "next"
  | "up"
  | "down"
  | "pageUp"
  | "pageDown"
  | "first"
  | "last";

/// Rows rendered above and below, so a quick scroll does not show a gap.
const EXTRA_ROWS = 2;
/// The picture, not the whole tile.
const PICTURE_RATIO = 0.75;
/// More tiles than this make scrolling slow.
const MAX_TILES = 280;

const columnsIn = (width: number, minTileWidth: number, gap: number) =>
  Math.max(1, Math.floor((width + gap) / (minTileWidth + gap)));

/// The smallest tile, from `wanted` up, that keeps the screen light. Only very
/// large screens need more than what the user chose.
export function tileWidthFor(
  wanted: number,
  screen: { width: number; height: number },
  { captionHeight, gap }: Pick<GridOptions, "captionHeight" | "gap">,
): number {
  for (let size = wanted; ; size += 10) {
    const columns = columnsIn(screen.width, size, gap);
    const row = size * PICTURE_RATIO + captionHeight + gap;
    const rows = Math.ceil(screen.height / row) + 1 + 2 * EXTRA_ROWS;
    if (columns === 1 || columns * rows <= MAX_TILES) return size;
  }
}

/// Where everything goes in a grid of equal tiles that is split in sections,
/// measured from its top left corner.
export class GridLayout {
  readonly columns: number;
  readonly tileWidth: number;
  readonly tileHeight: number;
  readonly count: number;
  /// Of the whole grid, so the scrollbar matches every item.
  readonly height: number;

  #options: GridOptions;
  /// Of each section: its first item and where it starts.
  #starts: number[] = [];
  #tops: number[] = [];

  constructor(options: GridOptions) {
    const { sections, width, minTileWidth, captionHeight, gap } = options;
    this.#options = options;
    this.columns = columnsIn(width, minTileWidth, gap);
    this.tileWidth = Math.max(0, (width - (this.columns - 1) * gap) / this.columns);
    this.tileHeight = Math.round(this.tileWidth * PICTURE_RATIO) + captionHeight;

    let [count, top] = [0, 0];
    for (const size of sections) {
      this.#starts.push(count);
      this.#tops.push(top);
      count += size;
      top += options.headerHeight + this.#rowsOf(size) * this.#rowHeight;
    }
    this.count = count;
    this.height = Math.max(0, top - gap);
  }

  get #rowHeight() {
    return this.tileHeight + this.#options.gap;
  }

  #rowsOf(items: number) {
    return Math.ceil(items / this.columns);
  }

  #sectionOf(index: number): number {
    return Math.max(0, this.#starts.findLastIndex((start) => start <= index));
  }

  /// Where the tiles of a section start, under its header.
  #tilesTop(section: number) {
    return this.#tops[section] + this.#options.headerHeight;
  }

  placeOf(index: number): Place {
    const section = this.#sectionOf(index);
    const position = index - this.#starts[section];
    return {
      left: (position % this.columns) * (this.tileWidth + this.#options.gap),
      top: this.#tilesTop(section) + Math.floor(position / this.columns) * this.#rowHeight,
      width: this.tileWidth,
      height: this.tileHeight,
    };
  }

  /// What has to exist to fill the space between `top` and `bottom`.
  window(top: number, bottom: number): SectionWindow[] {
    const extra = EXTRA_ROWS * this.#rowHeight;
    const shown: SectionWindow[] = [];
    this.#options.sections.forEach((size, section) => {
      const start = this.#tilesTop(section);
      const rows = this.#rowsOf(size);
      const end = start + rows * this.#rowHeight;
      if (size === 0 || end < top - extra || this.#tops[section] > bottom + extra) return;
      const row = (at: number) =>
        Math.min(Math.max(Math.floor((at - start) / this.#rowHeight), 0), rows);
      const [first, last] = [row(top - extra), row(bottom + extra + this.#rowHeight)];
      shown.push({
        section,
        top: this.#tops[section],
        start: this.#starts[section] + first * this.columns,
        end: this.#starts[section] + Math.min(last * this.columns, size),
        offset: start + first * this.#rowHeight,
      });
    });
    return shown;
  }

  /// The items that a rectangle touches.
  within(box: Place): number[] {
    const [right, bottom] = [box.left + box.width, box.top + box.height];
    const found: number[] = [];
    this.#options.sections.forEach((size, section) => {
      const start = this.#tilesTop(section);
      const first = Math.max(0, Math.floor((box.top - start) / this.#rowHeight));
      const last = Math.min(this.#rowsOf(size) - 1, Math.floor((bottom - start) / this.#rowHeight));
      const from = this.#starts[section];
      for (let index = from + first * this.columns; index < from + Math.min(size, (last + 1) * this.columns); index += 1) {
        const { left, top, width, height } = this.placeOf(index);
        if (left < right && left + width > box.left && top < bottom && top + height > box.top) {
          found.push(index);
        }
      }
    });
    return found;
  }

  /// The first item that starts at `top` or below.
  firstFrom(top: number): number {
    const section = this.#tops.findIndex(
      (start, at) => (this.#tops[at + 1] ?? Infinity) > top || start >= top,
    );
    if (section < 0) return 0;
    const row = Math.max(0, Math.ceil((top - this.#tilesTop(section)) / this.#rowHeight));
    const index = this.#starts[section] + row * this.columns;
    return Math.min(index, this.#starts[section] + this.#options.sections[section], this.count - 1);
  }

  /// Where a key leads from `index`. Up and down keep the column, also from one
  /// section to the next.
  step(index: number, step: GridStep, pageHeight: number): number {
    const last = this.count - 1;
    const page = Math.max(1, Math.floor(pageHeight / this.#rowHeight));
    switch (step) {
      case "previous":
        return Math.max(0, index - 1);
      case "next":
        return Math.min(last, index + 1);
      case "first":
        return 0;
      case "last":
        return last;
      case "up":
        return this.#rowsAway(index, -1);
      case "down":
        return this.#rowsAway(index, 1);
      case "pageUp":
        return this.#rowsAway(index, -page);
      case "pageDown":
        return this.#rowsAway(index, page);
    }
  }

  #rowsAway(index: number, rows: number): number {
    const { sections } = this.#options;
    let section = this.#sectionOf(index);
    const position = index - this.#starts[section];
    const column = position % this.columns;
    let row = Math.floor(position / this.columns) + rows;
    while (row < 0 && section > 0) {
      section -= 1;
      row += this.#rowsOf(sections[section]);
    }
    while (row >= this.#rowsOf(sections[section]) && section < sections.length - 1) {
      row -= this.#rowsOf(sections[section]);
      section += 1;
    }
    // At either end there is nowhere to go, except for the last, shorter row.
    if (row < 0) return rows === -1 ? index : column;
    const wanted = this.#starts[section] + row * this.columns + column;
    const end = this.#starts[section] + sections[section] - 1;
    if (row >= this.#rowsOf(sections[section])) return rows === 1 ? index : end;
    return Math.min(wanted, end);
  }
}
