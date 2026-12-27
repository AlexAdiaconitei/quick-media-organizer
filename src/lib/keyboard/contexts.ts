import { tick } from "svelte";

import { hasModifier, isMacPlatform, isSkipShortcut, modKey } from "../shortcuts";
import { editorShortcuts } from "../editor/shortcuts";
import type { App } from "../state/app.svelte";
import { shortcutActions } from "./actions";
import { browserAction } from "./browser";
import type { ShortcutAction } from "./reference";
import type { ShortcutContext } from "./registry";

const key = (name: string) => (event: KeyboardEvent) => event.key === name;
const mod = (letter: string) => (event: KeyboardEvent) => modKey(event) === letter;
type Matcher = (event: KeyboardEvent) => boolean;
const either = (one: Matcher, other: Matcher) => (event: KeyboardEvent) => one(event) || other(event);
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

/// Keys of the list of folders. They also work from its search field, and
/// from nowhere in particular.
const inList = (name: string) => (event: KeyboardEvent) => {
  const target = targetOf(event);
  return (
    event.key === name &&
    !event.altKey &&
    !hasModifier(event) &&
    (target?.id === "home-search" || isRowOrPage(target))
  );
};
/// Same, but in the search field they edit the text.
const onRow = (name: string) => (event: KeyboardEvent) =>
  event.key === name && !hasModifier(event) && isRowOrPage(targetOf(event));

function isRowOrPage(target: HTMLElement | null): boolean {
  return !target || target.tagName === "BODY" || !!target.closest(".workspace-open");
}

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

/// Only outside text fields.
const letter = (name: string) => (event: KeyboardEvent) =>
  event.key.toLowerCase() === name &&
  !event.repeat &&
  !hasModifier(event) &&
  !event.altKey &&
  !isTextField(targetOf(event));
/// Like `altBracket`: on a Mac, Option+E starts an accent while typing.
const altLetter = (name: string) => (event: KeyboardEvent) =>
  event.altKey &&
  event.code === `Key${name.toUpperCase()}` &&
  !event.repeat &&
  !hasModifier(event) &&
  !event.getModifierState("AltGraph") &&
  !(isMacPlatform() && isTextField(targetOf(event)));

const isGridKey = letter("g");
const isAltGridKey = altLetter("g");
const isEditKey = letter("e");
const isAltEditKey = altLetter("e");
/// Not while held down: opening a file from the grid with a long press would
/// go on to save it.
const isNewEnter = (event: KeyboardEvent) => event.key === "Enter" && !event.repeat;

/// The number of a favorite folder. Not on a field or a list that is open,
/// where a digit is something else.
const isFavoriteKey = (event: KeyboardEvent) => {
  const target = targetOf(event);
  return (
    /^[1-9]$/.test(event.key) &&
    !event.repeat &&
    !event.altKey &&
    !hasModifier(event) &&
    !isTextField(target) &&
    !isOpenList(target)
  );
};
const isOpenList = (target: HTMLElement | null) =>
  target?.getAttribute?.("aria-haspopup") === "listbox" &&
  target.getAttribute("aria-expanded") === "true";
/// On a folder, these keys would seem to be for the folder.
const isFolder = (target: HTMLElement | null) => !!target?.closest('[role="tree"]');
const isRenameKey = (event: KeyboardEvent) =>
  event.key === "F2" && !event.repeat && !event.altKey && !hasModifier(event);

/// Every shortcut of the app, most specific situation first: what is on top of
/// the screen answers before what is underneath.
export function appShortcuts(app: App): ShortcutContext[] {
  const { batch, folderPicker, gallery, home, jobs, notices, organizer, preferences, updates, workspace } = app;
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
  const canNavigate = () => app.reviewing && workspace.idle;
  const canEdit = () => canNavigate() && !!workspace.data.item?.is_video;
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
      // Files are being moved: only that can be stopped.
      id: "progress",
      active: () => workspace.blockShown,
      exclusive: true,
      shortcuts: [
        {
          id: "progress.cancel",
          matches: key("Escape"),
          when: () => !workspace.cancellingBlock,
          run: workspace.cancelBlock,
        },
      ],
    },
    {
      id: "drag",
      active: () => !!organizer.drag,
      exclusive: true,
      shortcuts: [{ id: "drag.cancel", matches: key("Escape"), run: organizer.cancelDrag }],
    },
    {
      id: "bulkRename",
      active: () => !!organizer.rename,
      exclusive: true,
      shortcuts: [{ id: "bulkRename.close", matches: key("Escape"), run: organizer.closeRename }],
    },
    {
      // Listens for its own Escape.
      id: "update",
      active: () => updates.dialogOpen,
      exclusive: true,
      shortcuts: [],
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
      // Listens for its own Escape.
      id: "batchReplace",
      active: () => !!batch.replacing,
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
      id: "jobs",
      active: () => jobs.panelOpen,
      exclusive: true,
      shortcuts: [{ id: "jobs.close", matches: key("Escape"), run: app.closeJobs }],
    },
    {
      id: "export",
      active: () => !!app.editing?.export.open,
      exclusive: true,
      shortcuts: [
        { id: "export.close", matches: key("Escape"), run: () => app.editing?.export.close() },
      ],
    },
    {
      // Nothing of what is behind it answers, not even undo.
      id: "editor.field",
      active: (event) => !!app.editing && isTextField(targetOf(event)),
      exclusive: true,
      shortcuts: [],
    },
    {
      id: "editor",
      active: () => !!app.editing,
      exclusive: true,
      get shortcuts() {
        return editorShortcuts(app);
      },
    },
    {
      // Nothing here reaches the files of the view underneath.
      id: "batch",
      active: () => app.view === "batch",
      exclusive: true,
      shortcuts: [
        {
          id: "batch.clearSearch",
          matches: (event) =>
            event.key === "Escape" && targetOf(event) === batch.browser.searchField,
          when: () => !!batch.browser.query,
          run: () => (batch.browser.query = ""),
        },
        { id: "batch.close", matches: either(key("Escape"), mod("b")), run: app.closeBatch },
        { id: "batch.options", matches: mod("o"), run: actions.options },
        { id: "batch.search", matches: mod("f"), run: () => batch.browser.searchField?.focus() },
        {
          id: "batch.help",
          matches: (event) => isHelpKey(event) && !isTextField(targetOf(event)),
          run: app.openHelp,
        },
      ],
    },
    {
      // Under the dialogs, which can be opened from it.
      id: "welcome",
      active: () => preferences.showWelcome,
      exclusive: true,
      shortcuts: [
        { id: "welcome.close", matches: key("Escape"), run: app.closeWelcome },
        {
          id: "welcome.start",
          matches: (event) => isNewEnter(event) && targetOf(event)?.tagName === "BODY",
          run: app.closeWelcome,
        },
        { id: "welcome.help", matches: isHelpKey, run: app.openHelp },
        { id: "welcome.options", matches: mod("o"), run: app.openOptions },
        { id: "welcome.batch", matches: mod("b"), run: app.openBatch },
      ],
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
      id: "home",
      active: () => app.view === "home",
      exclusive: true,
      shortcuts: [
        { id: "home.previous", matches: inList("ArrowUp"), run: () => home.move("previous") },
        { id: "home.next", matches: inList("ArrowDown"), run: () => home.move("next") },
        { id: "home.first", matches: onRow("Home"), run: () => home.move("first") },
        { id: "home.last", matches: onRow("End"), run: () => home.move("last") },
        {
          id: "home.open",
          // A focused row or button answers to its own Enter.
          matches: (event) => inList("Enter")(event) && !event.repeat && !isInteractive(targetOf(event)),
          run: () => home.selected && void home.open(home.selected),
        },
        {
          id: "home.remove",
          matches: (event) => isDeleteKey(event) && onRow("Delete")(event),
          when: () => !!home.marked,
          run: () => home.selected && home.remove(home.selected),
        },
        {
          id: "home.rename",
          matches: onRow("F2"),
          when: () => !!home.marked,
          run: () => home.selected && home.startRenaming(home.selected),
        },
        {
          id: "home.search",
          matches: mod("f"),
          when: () => !!home.searchField,
          run: () => home.searchField?.focus(),
        },
        {
          id: "home.cancelOpening",
          matches: key("Escape"),
          when: () => !!workspace.opening,
          run: () => void home.cancelOpening(),
        },
        {
          id: "home.clearSearch",
          matches: key("Escape"),
          when: () => !!home.query,
          run: () => {
            home.query = "";
            void home.focus();
          },
        },
        {
          id: "home.help",
          matches: (event) => isHelpKey(event) && !isTextField(targetOf(event)),
          run: app.openHelp,
        },
      ],
    },
    {
      // Nothing here reaches the file under review, which is not on screen.
      id: "grid",
      active: () => app.view === "grid",
      exclusive: true,
      shortcuts: [
        { id: "grid.close", matches: either(isGridKey, isAltGridKey), run: app.closeGrid },
        {
          id: "grid.edit",
          matches: either(isEditKey, isAltEditKey),
          when: () => !!gallery.browser.cursorItem?.is_video,
          run: () => app.editFromGrid(gallery.browser.cursorItem),
        },
        {
          id: "grid.favorite",
          matches: isFavoriteKey,
          run: (event) => app.moveToFavorite(Number(event.key)),
        },
        {
          id: "grid.move",
          matches: letter("m"),
          when: () => organizer.targets.length > 0,
          run: organizer.chooseFolder,
        },
        {
          id: "grid.trash",
          matches: either(
            (event) =>
              isDeleteKey(event) && !isTextField(targetOf(event)) && !isFolder(targetOf(event)),
            (event) => mod("d")(event) && !event.repeat,
          ),
          run: () => void organizer.trash(),
        },
        {
          id: "grid.rename",
          matches: (event) => isRenameKey(event) && !isFolder(targetOf(event)),
          run: organizer.openRename,
        },
        {
          // While searching, it undoes what was typed.
          id: "grid.undo",
          matches: (event) => mod("z")(event) && !isTextField(targetOf(event)),
          run: () => void organizer.undo(),
        },
        {
          id: "grid.leaveSearch",
          matches: (event) =>
            ["Enter", "ArrowDown"].includes(event.key) &&
            targetOf(event) === gallery.browser.searchField,
          when: () => !!gallery.browser.root,
          run: app.focusMain,
        },
        {
          id: "grid.open",
          matches: (event) =>
            isNewEnter(event) && !isInteractive(targetOf(event)) && !isTextField(targetOf(event)),
          when: () => !!gallery.browser.cursorItem,
          run: () => void app.review(gallery.browser.cursorItem),
        },
        {
          id: "grid.search",
          matches: mod("f"),
          run: () => gallery.browser.searchField?.focus(),
        },
        {
          id: "grid.clearSearch",
          matches: (event) =>
            event.key === "Escape" && targetOf(event) === gallery.browser.searchField,
          run: () => {
            gallery.browser.query = "";
            void tick().then(app.focusMain);
          },
        },
        {
          id: "grid.clearSelection",
          matches: key("Escape"),
          when: () => gallery.browser.selected.size > 0,
          run: () => gallery.browser.clearSelection(),
        },
        {
          id: "grid.help",
          matches: (event) => isHelpKey(event) && !isTextField(targetOf(event)),
          run: app.openHelp,
        },
        {
          // The grid answers to its own keys. These are for when nothing has
          // the focus, such as after clicking beside it.
          id: "grid.keys",
          matches: (event) =>
            targetOf(event)?.tagName === "BODY" && !!browserAction(event, gallery.browser),
          run: (event) => browserAction(event, gallery.browser)?.(),
        },
      ],
    },
    {
      // Also from the card at the end of the queue.
      id: "review.grid",
      active: () => app.view === "workspace" && workspace.idle,
      shortcuts: [
        { id: "review.openGrid", matches: isGridKey, run: actions.grid },
        { id: "review.openGridAnywhere", matches: isAltGridKey, run: actions.grid },
      ],
    },
    {
      // Modifier shortcuts keep working while a name is being typed.
      id: "file",
      active: () => app.reviewing,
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
        { id: "editor.openAnywhere", matches: isAltEditKey, when: canEdit, run: actions.edit },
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
        { id: "rename.save", matches: isNewEnter, run: actions.save },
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
          id: "editor.open",
          matches: isEditKey,
          when: canEdit,
          run: actions.edit,
        },
        {
          id: "review.trash",
          matches: (event) => isDeleteKey(event) && !isTextField(targetOf(event)),
          run: actions.trash,
        },
        {
          id: "review.favorite",
          matches: isFavoriteKey,
          run: (event) => app.moveToFavorite(Number(event.key)),
        },
        { id: "review.disarm", matches: key("Escape"), when: armed, run: actions.cancel },
      ],
    },
    {
      id: "workspace",
      active: (event) => !isInteractive(targetOf(event)) && canNavigate(),
      shortcuts: [
        { id: "help.open", matches: isHelpKey, run: actions.help },
        { id: "workspace.save", matches: isNewEnter, run: actions.save },
        { id: "workspace.next", matches: key("ArrowRight"), run: next },
        { id: "workspace.previous", matches: key("ArrowLeft"), run: previous },
      ],
    },
  ];
}
