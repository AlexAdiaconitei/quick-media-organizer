import { format, t, type Locale } from "./i18n";
import type { WorkspaceInfo } from "./types";

/// From here on, looking for a folder by eye takes longer than typing.
export const SEARCH_FROM = 7;

const lastOpened = (workspace: WorkspaceInfo) => workspace.last_opened_at ?? "";

/// Same order as the backend: pinned first, then the last ones opened.
export function sortWorkspaces(workspaces: WorkspaceInfo[]): WorkspaceInfo[] {
  return workspaces.toSorted(
    (left, right) =>
      Number(right.pinned) - Number(left.pinned) ||
      lastOpened(right).localeCompare(lastOpened(left), "en"),
  );
}

/// The one Enter opens when nobody has chosen: a pinned folder may come first
/// on the list, but the user was working on this one.
export function lastWorkspace(workspaces: WorkspaceInfo[]): WorkspaceInfo | undefined {
  return workspaces.reduce<WorkspaceInfo | undefined>(
    (last, workspace) =>
      !last || lastOpened(workspace) > lastOpened(last) ? workspace : last,
    undefined,
  );
}

const plain = (text: string) =>
  text
    .normalize("NFD")
    .replace(/\p{Diacritic}/gu, "")
    .toLowerCase();

/// Every word has to be in the name or in the path, in any order.
export function filterWorkspaces(workspaces: WorkspaceInfo[], query: string): WorkspaceInfo[] {
  const words = plain(query).split(/\s+/).filter(Boolean);
  return workspaces.filter((workspace) => {
    const text = plain(`${workspace.name} ${workspace.path}`);
    return words.every((word) => text.includes(word));
  });
}

export interface WorkspaceProgress {
  pending: number;
  total: number;
  percent: number;
  finished: boolean;
}

/// Null until the folder is opened for the first time.
export function workspaceProgress({ summary }: WorkspaceInfo): WorkspaceProgress | null {
  if (!summary) return null;
  // Deleted and moved files leave the queue but they are work done.
  const total = summary.total + summary.stats.trashed + summary.stats.moved;
  const { pending } = summary;
  return {
    pending,
    total,
    percent: total === 0 ? 100 : ((total - pending) / total) * 100,
    finished: pending === 0,
  };
}

const startOfDay = (date: Date) => new Date(date.getFullYear(), date.getMonth(), date.getDate());

export function openedLabel(locale: Locale, workspace: WorkspaceInfo, now = new Date()): string {
  const opened = new Date(workspace.last_opened_at ?? "");
  if (Number.isNaN(opened.getTime())) return t(locale, "home.neverOpened");
  // Rounded, because a day with a clock change does not last 24 hours.
  const days = Math.round((startOfDay(now).getTime() - startOfDay(opened).getTime()) / 86_400_000);
  if (days <= 0) {
    const time = opened.toLocaleTimeString(locale, { hour: "numeric", minute: "2-digit" });
    return format(locale, "home.openedToday", { time });
  }
  const when =
    days < 30
      ? new Intl.RelativeTimeFormat(locale, { numeric: "auto" }).format(-days, "day")
      : opened.toLocaleDateString(locale, { day: "numeric", month: "short", year: "numeric" });
  return format(locale, "home.opened", { when });
}

export function formatCount(locale: Locale, count: number): string {
  // Spanish leaves four digits together by default, unlike every other number here.
  return new Intl.NumberFormat(locale, { useGrouping: "always" } as Intl.NumberFormatOptions).format(count);
}
