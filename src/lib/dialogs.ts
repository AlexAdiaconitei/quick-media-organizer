import { tick } from "svelte";

/// Those on screen, the one on top last.
const open: HTMLElement[] = [];

const FOCUSABLE =
  "a[href], button, input, select, textarea, summary, video[controls], [tabindex]";

/// Where Tab can stop inside a dialog, in order.
function stops(card: HTMLElement): HTMLElement[] {
  const found = [...card.querySelectorAll<HTMLElement>(FOCUSABLE)].filter(
    (element) =>
      element.tabIndex >= 0 && !element.matches(":disabled") && element.getClientRects().length > 0,
  );
  // Of a group of radio buttons, Tab only stops at the chosen one.
  const chosen = new Set(
    found.filter((element) => element.matches("[type=radio]:checked")).map(nameOf),
  );
  return found.filter(
    (element) =>
      !element.matches("[type=radio]") ||
      element.matches(":checked") ||
      !chosen.has(nameOf(element)),
  );
}

const nameOf = (element: HTMLElement) => (element as HTMLInputElement).name;

/// The errors stay within reach: one may be about the dialog itself.
function keepInside(card: HTMLElement, event: KeyboardEvent) {
  const errors = document.querySelector<HTMLElement>(".notice-dock");
  const all = [...stops(card), ...(errors ? stops(errors) : [])];
  const at = all.indexOf(document.activeElement as HTMLElement);
  event.preventDefault();
  if (event.shiftKey) all.at(at > 0 ? at - 1 : -1)?.focus();
  else (all[at + 1] ?? all[0])?.focus();
}

/// For when what had the focus is gone: to the dialog on top, or `goHome`.
export function restoreFocus(goHome: () => void) {
  if (document.activeElement !== document.body) return;
  const top = open.at(-1);
  if (top) top.focus({ preventScroll: true });
  else goHome();
}

/// The keyboard stays in a dialog while it is the one on top, and goes back to
/// where it was when it closes. Call it before the dialog is drawn: something
/// in it may take the focus at once. The result is an attachment.
///
/// What was clicked with the mouse does not get the focus back: the user was
/// not there with the keyboard, and `goHome` has a better place for it.
export function holdFocus(goHome: () => void) {
  const before = document.activeElement;
  const wasInUse = before !== document.body && !!before?.matches(":focus-visible");

  return (card: HTMLElement) => {
    open.push(card);
    if (!card.contains(document.activeElement)) card.focus({ preventScroll: true });
    const onKeydown = (event: KeyboardEvent) => {
      if (event.key !== "Tab" || event.defaultPrevented || open.at(-1) !== card) return;
      keepInside(card, event);
    };
    window.addEventListener("keydown", onKeydown);

    return () => {
      window.removeEventListener("keydown", onKeydown);
      open.splice(open.indexOf(card), 1);
      void tick().then(() => {
        const below = open.at(-1);
        const canGoBack = below ? below.contains(before) : wasInUse;
        // Whoever closed it may have put the focus somewhere already.
        if (canGoBack && before instanceof HTMLElement && document.activeElement === document.body)
          before.focus({ preventScroll: true });
        restoreFocus(goHome);
      });
    };
  };
}
