import type { Locale } from "./types";

/// The start screen is drawn by app.html before any of this loads.
const splash = () => (typeof document === "undefined" ? null : document.getElementById("splash"));

export function removeSplash() {
  splash()?.remove();
}

/// Replaces the spinner with what to do about it.
export function failSplash() {
  splash()?.dispatchEvent(new Event("failed"));
}

/// For screen readers, and for the next splash: it is drawn before the stored
/// settings can be read.
export function rememberLanguage(locale: Locale) {
  if (typeof document === "undefined") return;
  document.documentElement.lang = locale;
  try {
    localStorage.setItem("qmo-locale", locale);
  } catch {
    // The splash falls back to the language of the system.
  }
}
