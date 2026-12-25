import { naturalCompare } from "./gallery";

export type FolderGroup = "favorites" | "recent" | "all";

/// One line of the folder panel. Without `folder` it is the title of a group.
export interface FolderRow {
  /// The same folder can be in more than one group.
  id: string;
  group: FolderGroup;
  folder: string | null;
  /// What to show: the last part of the path inside the tree.
  name: string;
  /// 1 for the titles.
  level: number;
  /// Null when there is nothing inside.
  open: boolean | null;
  /// The key that moves files there.
  digit: number | null;
}

/// How many favorites have a key.
const DIGITS = 9;

export const groupId = (group: FolderGroup) => group;
export const rowId = (group: FolderGroup, folder: string) => `${group}:${folder}`;

/// The lines that are in sight. `closed` has the ids of the groups that the
/// user closed, and `opened` those of the folders that they opened.
export function folderRows({
  favorites,
  recent,
  existing,
  closed,
  opened,
}: {
  favorites: readonly string[];
  recent: readonly string[];
  existing: readonly string[];
  closed: ReadonlySet<string>;
  opened: ReadonlySet<string>;
}): FolderRow[] {
  const rows: FolderRow[] = [];
  const title = (group: FolderGroup, count: number): boolean => {
    const open = count > 0 ? !closed.has(groupId(group)) : null;
    rows.push({ id: groupId(group), group, folder: null, name: "", level: 1, open, digit: null });
    return open === true;
  };

  for (const [group, folders] of [["favorites", favorites], ["recent", recent]] as const) {
    if (group === "recent" && folders.length === 0) continue;
    if (!title(group, folders.length)) continue;
    folders.forEach((folder, index) => {
      const digit = group === "favorites" && index < DIGITS ? index + 1 : null;
      rows.push({ id: rowId(group, folder), group, folder, name: folder, level: 2, open: null, digit });
    });
  }

  const children = childrenOf(existing);
  const add = (parent: string, level: number) => {
    for (const folder of children.get(parent) ?? []) {
      const id = rowId("all", folder);
      const open = children.has(folder) ? opened.has(id) : null;
      const name = folder.slice(folder.lastIndexOf("/") + 1);
      rows.push({ id, group: "all", folder, name, level, open, digit: null });
      if (open) add(folder, level + 1);
    }
  };
  if (title("all", children.get("")?.length ?? 0)) add("", 2);
  return rows;
}

/// By parent, "" for the album itself. A folder counts even if only something
/// inside it is on the list.
function childrenOf(folders: readonly string[]): Map<string, string[]> {
  const known = new Set<string>();
  for (const folder of folders) {
    const parts = folder.split("/");
    for (let end = 1; end <= parts.length; end += 1) known.add(parts.slice(0, end).join("/"));
  }
  const children = new Map<string, string[]>();
  for (const folder of [...known].sort(naturalCompare)) {
    const parent = folder.slice(0, Math.max(0, folder.lastIndexOf("/")));
    const list = children.get(parent);
    if (list) list.push(folder);
    else children.set(parent, [folder]);
  }
  return children;
}
