/// One key combination and what it does.
export interface Shortcut {
  /// Names the shortcut in tests and while debugging.
  id: string;
  matches: (event: KeyboardEvent) => boolean;
  /// When false the shortcut does not exist right now: the key goes on to the
  /// next candidate and keeps its default behaviour.
  when?: () => boolean;
  run: (event: KeyboardEvent) => void;
}

/// A group of shortcuts that applies in the same situation.
export interface ShortcutContext {
  id: string;
  active: (event: KeyboardEvent) => boolean;
  /// Keeps every key to itself while active, including the ones it does not
  /// use. For dialogs, and for fields where typing must stay typing.
  exclusive?: boolean;
  shortcuts: Shortcut[];
}

/// Builds the app's keydown handler. Contexts are asked in order, the first
/// shortcut that applies runs and cancels the browser's default. Returns the
/// id of the shortcut that ran, or null. A key some dialog or field already
/// used is left alone: closing a dialog must not also act on what is behind it.
export function createKeyHandler(contexts: ShortcutContext[]) {
  return (event: KeyboardEvent): string | null => {
    if (event.defaultPrevented) return null;
    for (const context of contexts) {
      if (!context.active(event)) continue;

      const shortcut = context.shortcuts.find(
        (candidate) => candidate.matches(event) && (candidate.when?.() ?? true),
      );
      if (shortcut) {
        event.preventDefault();
        shortcut.run(event);
        return shortcut.id;
      }
      if (context.exclusive) return null;
    }
    return null;
  };
}
