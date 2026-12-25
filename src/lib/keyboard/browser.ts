import type { GridStep } from "../gridLayout";
import { hasModifier, isMacPlatform } from "../shortcuts";
import type { MediaBrowser } from "../state/mediaBrowser.svelte";

const STEPS: Record<string, GridStep> = {
  ArrowLeft: "previous",
  ArrowRight: "next",
  ArrowUp: "up",
  ArrowDown: "down",
  PageUp: "pageUp",
  PageDown: "pageDown",
  Home: "first",
  End: "last",
};

/// What a key does in a grid of files, or null if it means nothing there.
/// `toggling` is for lists where files are ticked one by one: the keyboard
/// moves without changing what is ticked.
export function browserAction(
  event: KeyboardEvent,
  browser: MediaBrowser,
  { toggling = false } = {},
): (() => void) | null {
  if (event.altKey) return null;
  const mod = hasModifier(event);
  const step = STEPS[event.key];
  if (step) {
    return () =>
      browser.move(step, { extend: event.shiftKey, keep: mod || (toggling && !event.shiftKey) });
  }
  if (event.key === " " && !event.shiftKey && !(mod && isMacPlatform())) {
    // Held down it would only flicker.
    return () => {
      if (!event.repeat) browser.toggle(browser.positionOf(browser.cursor));
    };
  }
  if (mod && !event.shiftKey && event.key.toLowerCase() === "a") return () => browser.selectShown();
  return null;
}
