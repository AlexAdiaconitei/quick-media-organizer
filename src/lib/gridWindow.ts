export interface GridLayout {
  count: number;
  /// Of the grid, without scrollbar.
  width: number;
  minTileWidth: number;
  tileHeight: number;
  gap: number;
}

export interface GridWindow {
  columns: number;
  /// Items to render: from `start` up to, but not including, `end`.
  start: number;
  end: number;
  /// Where the first rendered row goes.
  offset: number;
  /// Of the whole grid, so the scrollbar matches every item.
  height: number;
}

/// Rows rendered above and below, so a quick scroll does not show a gap.
const EXTRA_ROWS = 2;

/// Which part of a grid has to exist to fill the space between `top` and
/// `bottom`, measured from the top of the grid.
export function gridWindow(layout: GridLayout, top: number, bottom: number): GridWindow {
  const { count, width, minTileWidth, tileHeight, gap } = layout;
  const columns = Math.max(1, Math.floor((width + gap) / (minTileWidth + gap)));
  const rows = Math.ceil(count / columns);
  const rowHeight = tileHeight + gap;
  const clamp = (row: number) => Math.min(Math.max(row, 0), rows);
  const first = clamp(Math.floor(top / rowHeight) - EXTRA_ROWS);
  const last = clamp(Math.ceil(bottom / rowHeight) + EXTRA_ROWS);
  return {
    columns,
    start: first * columns,
    end: Math.min(last * columns, count),
    offset: first * rowHeight,
    height: rows === 0 ? 0 : rows * rowHeight - gap,
  };
}
