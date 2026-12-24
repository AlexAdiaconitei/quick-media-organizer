import type { FrontendState } from "../types";

/// How far into the folder the user is, for the header and the shortcut bar.
export function queueProgress(state: Pick<FrontendState, "current_index" | "total" | "stats">) {
  // Position, not a running action tally: trashed/moved items leave the
  // queue, so they offset the index. Going back has to make it decrease.
  const removed = state.stats.trashed + state.stats.moved;
  const total = state.total + removed;
  if (total === 0) return { current: 0, total: 0, percent: 0 };

  const current = Math.min(state.current_index + removed + 1, total);
  return { current, total, percent: Math.min(100, (current / total) * 100) };
}
