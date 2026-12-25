import type { App } from "../state/app.svelte";
import type { ShortcutAction } from "./reference";

/// What each shortcut does, whether it comes from the keyboard or from its
/// button in the shortcut bar. Running one lights up its button.
export function shortcutActions(app: App): Record<ShortcutAction, () => void> {
  const { folderPicker, jobs, notices, workspace } = app;

  const flash = (action: ShortcutAction, run: () => unknown) => () => {
    notices.flashKey(action);
    void run();
  };

  return {
    save: flash("save", workspace.save),
    folder: flash("folder", folderPicker.show),
    trash: flash("trash", workspace.trash),
    skip: flash("skip", () => workspace.skip(1)),
    previous: flash("previous", () => workspace.skip(-1)),
    next: flash("next", () => workspace.skip(1)),
    undo: flash("undo", workspace.undo),
    metadata: flash("metadata", app.toggleMetadata),
    batch: flash("batch", jobs.openPanel),
    options: flash("options", app.openOptions),
    trimStart: flash("trimStart", workspace.trimStartHere),
    trimEnd: flash("trimEnd", workspace.trimEndHere),
    edit: flash("edit", app.editCurrent),
    grid: flash("grid", app.openGrid),
    help: flash("help", app.openHelp),
    cancel: flash("cancel", () => workspace.armFolder(null)),
  };
}
