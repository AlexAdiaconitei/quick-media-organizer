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

/// The rows worth showing next to the current file.
export function barShortcuts(
  locale: Locale,
  { video, armed }: { video: boolean; armed: boolean },
): ShortcutEntry[] {
  return shortcutReference(locale).filter(({ action }) => {
    if (["trimStart", "trimEnd", "edit"].includes(action)) return video;
    if (action === "cancel") return armed;
    return true;
  });
}
