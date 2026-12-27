import type { Locale } from "../types";
import { batch } from "./batch";
import { bulk } from "./bulk";
import { clips } from "./clips";
import { editor } from "./editor";
import { grid } from "./grid";
import { home } from "./home";
import { options } from "./options";
import { player } from "./player";
import { preview } from "./preview";
import { shell } from "./shell";
import { shortcuts } from "./shortcuts";
import { storage } from "./storage";
import { storagePanel } from "./storagePanel";
import { support } from "./support";
import { timeline } from "./timeline";
import { trim } from "./trim";
import { update } from "./update";
import { workspace } from "./workspace";

export type { Locale };

/// One file per area, each holding its English and Spanish side by side. The
/// tables are merged here, so a key keeps its name wherever it is declared.
export const areas = { shell, home, grid, bulk, workspace, shortcuts, player, preview, timeline, editor, clips, trim, options, batch, update, support, storage, storagePanel };

const messages = {
  en: {
    ...shell.en,
    ...home.en,
    ...grid.en,
    ...bulk.en,
    ...workspace.en,
    ...shortcuts.en,
    ...player.en,
    ...preview.en,
    ...timeline.en,
    ...editor.en,
    ...clips.en,
    ...trim.en,
    ...options.en,
    ...batch.en,
    ...update.en,
    ...support.en,
    ...storage.en,
    ...storagePanel.en,
  },
  es: {
    ...shell.es,
    ...home.es,
    ...grid.es,
    ...bulk.es,
    ...workspace.es,
    ...shortcuts.es,
    ...player.es,
    ...preview.es,
    ...timeline.es,
    ...editor.es,
    ...clips.es,
    ...trim.es,
    ...options.es,
    ...batch.es,
    ...update.es,
    ...support.es,
    ...storage.es,
    ...storagePanel.es,
  },
};

export type Messages = (typeof messages)["en"];

export function t(locale: Locale, key: string): string {
  const table = messages[locale] as Record<string, unknown>;
  const parts = key.split(".");
  let value: unknown = table;
  for (const part of parts) {
    value = (value as Record<string, unknown> | undefined)?.[part];
  }
  return typeof value === "string" ? value : key;
}

export function format(
  locale: Locale,
  key: string,
  vars: Record<string, string | number>,
): string {
  let text = t(locale, key);
  for (const [name, val] of Object.entries(vars)) {
    text = text.split(`{${name}}`).join(String(val));
  }
  return text;
}

/// Renders a message named by the backend. An unknown key falls back to the
/// key itself rather than throwing, so a newer backend cannot blank the toast.
export function translate(
  locale: Locale,
  key: string,
  vars: Record<string, string | number> = {},
): string {
  return Object.keys(vars).length > 0 ? format(locale, key, vars) : t(locale, key);
}

/// True for a locale this build actually ships, so a settings file written by
/// a newer version cannot leave the UI untranslated.
export function isLocale(value: string | null | undefined): value is Locale {
  return value === "en" || value === "es";
}

export function detectLocale(): Locale {
  if (typeof navigator === "undefined") return "en";
  return navigator.language.toLowerCase().startsWith("es") ? "es" : "en";
}

export { messages };
