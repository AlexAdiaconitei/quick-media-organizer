import { isSkipShortcut, modKey, modLabel, skipModLabel } from "../shortcuts";
import type { App } from "../state/app.svelte";
import type { ShortcutContext } from "./registry";

const key = (name: string) => (event: KeyboardEvent) => event.key === name;
const mod = (letter: string) => (event: KeyboardEvent) => modKey(event) === letter;
const isHelpKey = (event: KeyboardEvent) =>
  event.key === "?" || (event.shiftKey && event.key === "/");

function isRenameInput(target: HTMLElement | null): boolean {
  return (
    target?.id === "rename-input" ||
    (target?.tagName === "INPUT" && target.classList.contains("rename-input"))
  );
}

/// Elements that already do something with Enter, the arrows or Space.
function isInteractive(target: HTMLElement | null): boolean {
  if (!target) return false;
  if (target.closest(".kbd-chip")) return true;
  return ["BUTTON", "SELECT", "VIDEO", "TEXTAREA"].includes(target.tagName);
}

const targetOf = (event: KeyboardEvent) => event.target as HTMLElement | null;

/// Every shortcut of the app, most specific situation first: what is on top of
/// the screen answers before what is underneath.
export function appShortcuts(app: App): ShortcutContext[] {
  const { folderPicker, jobs, notices, preferences, workspace } = app;

  const flash = (label: string, action: () => unknown) => () => {
    notices.flashKey(label);
    void action();
  };
  const save = flash("Enter", workspace.save);
  const previous = flash("ArrowLeft", () => workspace.skip(-1));
  const next = flash("ArrowRight", () => workspace.skip(1));
  const disarm = () => void workspace.armFolder(null);
  const armed = () => !!workspace.data.armed_folder;
  const canNavigate = () => workspace.ready && workspace.idle;
  const canTrim = () => !!workspace.data.item?.is_video && !!workspace.trimPanel;

  return [
    {
      // A pending question owns the keyboard until it is answered: both
      // listeners sit on `window`, so the dialog cannot stop this one.
      id: "confirm",
      active: () => !!notices.confirm,
      exclusive: true,
      shortcuts: [],
    },
    {
      id: "welcome",
      active: () => preferences.showWelcome,
      exclusive: true,
      shortcuts: [
        { id: "welcome.help", matches: isHelpKey, run: app.openHelp },
        { id: "welcome.options", matches: mod("o"), run: app.openOptions },
        { id: "welcome.batch", matches: mod("b"), run: jobs.openPanel },
      ],
    },
    {
      id: "folderPicker",
      active: () => folderPicker.open,
      exclusive: true,
      shortcuts: [
        { id: "folderPicker.close", matches: key("Escape"), run: folderPicker.close },
        {
          id: "folderPicker.confirm",
          // The search field and the buttons handle their own Enter.
          matches: (event) =>
            event.key === "Enter" &&
            !isInteractive(targetOf(event)) &&
            targetOf(event)?.id !== "folder-picker-input",
          run: () => void folderPicker.confirm(),
        },
      ],
    },
    {
      // The panel listens for its own Escape.
      id: "batch",
      active: () => jobs.panelOpen,
      exclusive: true,
      shortcuts: [],
    },
    {
      id: "options",
      active: () => app.showOptions,
      exclusive: true,
      shortcuts: [
        { id: "options.close", matches: key("Escape"), run: () => void app.closeOptions() },
      ],
    },
    {
      id: "help",
      active: () => app.showHelp,
      exclusive: true,
      shortcuts: [{ id: "help.close", matches: key("Escape"), run: app.closeHelp }],
    },
    {
      id: "global",
      active: () => true,
      shortcuts: [
        { id: "options.open", matches: mod("o"), run: flash(modLabel("O"), app.openOptions) },
        { id: "metadata.toggle", matches: mod("m"), run: () => app.toggleMetadata() },
        { id: "batch.open", matches: mod("b"), run: flash(modLabel("B"), jobs.openPanel) },
        {
          // Swallowed even when there is nothing to skip.
          id: "queue.skip",
          matches: isSkipShortcut,
          run: () => {
            if (canNavigate()) flash(skipModLabel(), () => workspace.skip(1))();
          },
        },
      ],
    },
    {
      // Modifier shortcuts keep working while a name is being typed.
      id: "file",
      active: () => workspace.ready && !jobs.running,
      shortcuts: [
        { id: "file.undo", matches: mod("z"), run: flash("Undo", workspace.undo) },
        { id: "folderPicker.open", matches: mod("f"), run: folderPicker.show },
        { id: "file.trash", matches: mod("d"), run: flash(modLabel("D"), workspace.trash) },
      ],
    },
    {
      id: "rename",
      active: (event) => isRenameInput(targetOf(event)),
      exclusive: true,
      shortcuts: [
        // The rename field takes focus on every new item, so the arrows would
        // otherwise be swallowed until the user clicked elsewhere. With nothing
        // typed there is no caret to move, so navigation wins.
        {
          id: "rename.previous",
          matches: key("ArrowLeft"),
          when: () => !workspace.renameValue && canNavigate(),
          run: previous,
        },
        {
          id: "rename.next",
          matches: key("ArrowRight"),
          when: () => !workspace.renameValue && canNavigate(),
          run: next,
        },
        { id: "rename.save", matches: key("Enter"), run: save },
        { id: "rename.disarm", matches: key("Escape"), when: armed, run: disarm },
      ],
    },
    {
      id: "workspace",
      active: (event) => !isInteractive(targetOf(event)) && canNavigate(),
      shortcuts: [
        {
          id: "trim.start",
          matches: key("["),
          when: canTrim,
          run: () => {
            workspace.panelTab = "rename";
            workspace.trimPanel?.setStartToPlayhead();
          },
        },
        {
          id: "trim.end",
          matches: key("]"),
          when: canTrim,
          run: () => {
            workspace.panelTab = "rename";
            workspace.trimPanel?.setEndToPlayhead();
          },
        },
        { id: "help.open", matches: isHelpKey, run: app.openHelp },
        { id: "workspace.disarm", matches: key("Escape"), when: armed, run: disarm },
        { id: "workspace.save", matches: key("Enter"), run: save },
        { id: "workspace.next", matches: key("ArrowRight"), run: next },
        { id: "workspace.previous", matches: key("ArrowLeft"), run: previous },
      ],
    },
  ];
}
