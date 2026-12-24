import { hasModifier, isMacPlatform, isSkipShortcut, modKey } from "../shortcuts";
import type { App } from "../state/app.svelte";
import { shortcutActions } from "./actions";
import type { ShortcutAction } from "./reference";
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

/// Fields where Delete and "[" edit the content.
function isTextField(target: HTMLElement | null): boolean {
  if (!target) return false;
  if (target.tagName === "INPUT") {
    return !["range", "checkbox", "radio", "button"].includes((target as HTMLInputElement).type);
  }
  return ["TEXTAREA", "SELECT"].includes(target.tagName) || target.isContentEditable;
}

/// Not while held down: that would delete file after file, or go on from the
/// last letter of a name to the file itself.
const isDeleteKey = (event: KeyboardEvent) =>
  event.key === "Delete" &&
  !event.repeat &&
  !event.shiftKey &&
  !event.altKey &&
  !hasModifier(event);

/// "[" and "]" by what they type, however the layout gets there: on a Spanish
/// keyboard that is AltGr, which may look like Ctrl+Alt.
const bracket = (char: "[" | "]") => (event: KeyboardEvent) =>
  event.key === char && !isTextField(targetOf(event));

/// Alt plus the bracket. The physical key counts too, because with Alt many
/// layouts type something else there.
const altBracket = (char: "[" | "]") => (event: KeyboardEvent) => {
  if (!event.altKey || hasModifier(event) || event.getModifierState("AltGraph")) return false;
  if (event.key === char) {
    // Option is how some Mac layouts type the bracket itself.
    return !(isMacPlatform() && isTextField(targetOf(event)));
  }
  return event.code === (char === "[" ? "BracketLeft" : "BracketRight");
};

/// Every shortcut of the app, most specific situation first: what is on top of
/// the screen answers before what is underneath.
export function appShortcuts(app: App): ShortcutContext[] {
  const { folderPicker, jobs, notices, preferences, updates, workspace } = app;
  const actions = shortcutActions(app);

  /// Holding the key goes as fast as files can be shown. Queueing the repeats
  /// would keep moving after the key is released.
  const move = (action: ShortcutAction) => (event: KeyboardEvent) => {
    if (event.repeat && workspace.skipping) return;
    actions[action]();
  };
  const previous = move("previous");
  const next = move("next");
  const skip = move("skip");
  const armed = () => !!workspace.data.armed_folder;
  const canNavigate = () => workspace.ready && workspace.idle;
  const canTrim = () =>
    workspace.idle && !!workspace.data.item?.is_video && !!workspace.trimPanel;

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
      // Listens for its own Escape.
      id: "update",
      active: () => updates.dialogOpen,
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
        { id: "options.open", matches: mod("o"), run: actions.options },
        { id: "metadata.toggle", matches: mod("m"), run: actions.metadata },
        { id: "batch.open", matches: mod("b"), run: actions.batch },
        {
          // Swallowed even when there is nothing to skip.
          id: "queue.skip",
          matches: isSkipShortcut,
          run: (event) => {
            if (canNavigate()) skip(event);
          },
        },
      ],
    },
    {
      // Modifier shortcuts keep working while a name is being typed.
      id: "file",
      active: () => workspace.ready && !jobs.running,
      shortcuts: [
        { id: "file.undo", matches: mod("z"), run: actions.undo },
        { id: "folderPicker.open", matches: mod("f"), run: actions.folder },
        { id: "file.trash", matches: mod("d"), run: actions.trash },
        {
          id: "trim.startAnywhere",
          matches: altBracket("["),
          when: canTrim,
          run: actions.trimStart,
        },
        {
          id: "trim.endAnywhere",
          matches: altBracket("]"),
          when: canTrim,
          run: actions.trimEnd,
        },
      ],
    },
    {
      id: "rename",
      active: (event) => isRenameInput(targetOf(event)),
      exclusive: true,
      shortcuts: [
        // The rename field takes focus on every new item, so these keys would
        // otherwise be swallowed until the user clicked elsewhere. With nothing
        // typed there is no text to move through or delete.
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
        {
          id: "rename.trash",
          matches: isDeleteKey,
          when: () => !workspace.renameValue && canNavigate(),
          run: actions.trash,
        },
        { id: "rename.save", matches: key("Enter"), run: actions.save },
        { id: "rename.disarm", matches: key("Escape"), when: armed, run: actions.cancel },
      ],
    },
    {
      // Keys that no button or player uses, so they work wherever the last
      // click left the focus.
      id: "review",
      active: canNavigate,
      shortcuts: [
        { id: "trim.start", matches: bracket("["), when: canTrim, run: actions.trimStart },
        { id: "trim.end", matches: bracket("]"), when: canTrim, run: actions.trimEnd },
        {
          id: "review.trash",
          matches: (event) => isDeleteKey(event) && !isTextField(targetOf(event)),
          run: actions.trash,
        },
        { id: "review.disarm", matches: key("Escape"), when: armed, run: actions.cancel },
      ],
    },
    {
      id: "workspace",
      active: (event) => !isInteractive(targetOf(event)) && canNavigate(),
      shortcuts: [
        { id: "help.open", matches: isHelpKey, run: actions.help },
        { id: "workspace.save", matches: key("Enter"), run: actions.save },
        { id: "workspace.next", matches: key("ArrowRight"), run: next },
        { id: "workspace.previous", matches: key("ArrowLeft"), run: previous },
      ],
    },
  ];
}
