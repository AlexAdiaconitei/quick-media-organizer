import { t, type Locale } from "../i18n";
import { altLabel, modLabel, skipModLabel } from "../shortcuts";

export type ShortcutAction =
  | "save"
  | "folder"
  | "trash"
  | "skip"
  | "previous"
  | "next"
  | "undo"
  | "metadata"
  | "batch"
  | "options"
  | "trimStart"
  | "trimEnd"
  | "edit"
  | "grid"
  | "help"
  | "cancel";

export interface ShortcutEntry {
  action: ShortcutAction;
  keys: string[];
  text: string;
}

/// The one list of shortcuts the app shows. The help lists all of them and the
/// shortcut bar those that apply; a test keeps `keyboard.mdx` on the same rows.
export function shortcutReference(locale: Locale): ShortcutEntry[] {
  const entry = (action: ShortcutAction, keys: string[], text: string) => ({
    action,
    keys,
    text: t(locale, text),
  });
  return [
    entry("save", ["Enter"], "shortcuts.enter"),
    entry("folder", [modLabel("F")], "shortcuts.folder"),
    entry("trash", [modLabel("D"), t(locale, "shortcuts.deleteKey")], "shortcuts.delete"),
    entry("skip", [skipModLabel()], "shortcuts.space"),
    entry("previous", ["←"], "shortcuts.prev"),
    entry("next", ["→"], "shortcuts.next"),
    entry("undo", [modLabel("Z")], "shortcuts.undo"),
    entry("metadata", [modLabel("M")], "shortcuts.info"),
    entry("batch", [modLabel("B")], "batch.open"),
    entry("options", [modLabel("O")], "shortcuts.options"),
    entry("trimStart", ["[", altLabel("[")], "trim.setStart"),
    entry("trimEnd", ["]", altLabel("]")], "trim.setEnd"),
    entry("edit", ["E", altLabel("E")], "shortcuts.edit"),
    entry("grid", ["G", altLabel("G")], "grid.title"),
    entry("help", ["?"], "shortcuts.help"),
    entry("cancel", ["Esc"], "shortcuts.cancel"),
  ];
}

/// What can be done with the file on screen. The rest has a button of its own
/// nearby, and is in the help.
export function barShortcuts(
  locale: Locale,
  { video, armed, first }: { video: boolean; armed: boolean; first: boolean },
): ShortcutEntry[] {
  const useful: Partial<Record<ShortcutAction, boolean>> = {
    save: true,
    folder: true,
    trash: true,
    previous: !first,
    next: true,
    undo: true,
    trimStart: video,
    trimEnd: video,
    edit: video,
    help: true,
    cancel: armed,
  };
  return shortcutReference(locale).filter(({ action }) => useful[action]);
}
