import { describe, expect, it } from "vitest";

import { areas, format, isLocale, messages, t } from "./index";

/// Walks a message table and yields every leaf as a dotted key.
function keysOf(table: unknown, prefix = ""): string[] {
  if (typeof table === "string") return [prefix];
  if (table === null || typeof table !== "object") return [];
  return Object.entries(table as Record<string, unknown>).flatMap(([name, value]) =>
    keysOf(value, prefix ? `${prefix}.${name}` : name),
  );
}

describe("message tables", () => {
  it("cover the same keys in every language", () => {
    const english = keysOf(messages.en).sort();
    const spanish = keysOf(messages.es).sort();

    expect(spanish.filter((key) => !english.includes(key))).toEqual([]);
    expect(english.filter((key) => !spanish.includes(key))).toEqual([]);
  });

  /// The areas are merged with a spread, where a repeated name would silently
  /// replace the whole group declared by another file.
  it("never declare the same top-level key in two areas", () => {
    for (const locale of ["en", "es"] as const) {
      const names = Object.values(areas).flatMap((area) => Object.keys(area[locale]));
      expect(names.filter((name, index) => names.indexOf(name) !== index)).toEqual([]);
    }
  });

  it("cover the same keys in every language, area by area", () => {
    for (const [name, area] of Object.entries(areas)) {
      expect(keysOf(area.es).sort(), `keys differ in i18n/${name}.ts`).toEqual(
        keysOf(area.en).sort(),
      );
    }
  });

  it("use the same placeholders in every language", () => {
    const placeholders = (text: string) =>
      [...text.matchAll(/\{(\w+)\}/g)].map((match) => match[1]).sort();

    for (const key of keysOf(messages.en)) {
      expect(placeholders(t("es", key)), `placeholders differ for ${key}`).toEqual(
        placeholders(t("en", key)),
      );
    }
  });

  /// The backend names these; a rename on either side must not go unnoticed.
  it("carry every message the backend can send", () => {
    const fromBackend = [
      "writeName",
      "action.renamed",
      "action.renamedAdjusted",
      "action.savedToFolder",
      "action.trashed",
      "action.undone",
      "action.trimmed",
      "action.notAVideo",
      "action.trimTooShort",
      "action.trimNothing",
      "action.trimInterrupted",
      "action.undoBlocked",
      "action.undoMissing",
      "action.undoGone",
      "action.trimmedEarlier",
      "action.trimUnreliable",
      "action.trimNoSpace",
      "action.trimInUse",
      "action.trimTracksDropped",
      "action.trimGapKept",
      "action.undoneKept",
      "action.undoneKeptMany",
      "action.undoUnavailable",
      "action.undoHistoryTrimmed",
      "bulk.cancelled",
      "bulk.changed",
      "bulk.denied",
      "bulk.failed",
      "bulk.held",
      "bulk.lost",
      "bulk.missing",
      "bulk.moved",
      "bulk.movedOne",
      "bulk.noSpace",
      "bulk.notSaved",
      "bulk.nothing",
      "bulk.partly",
      "bulk.postponed",
      "bulk.putBack",
      "bulk.renamed",
      "bulk.renamedOne",
      "bulk.someRenamed",
      "bulk.taken",
      "bulk.trashed",
      "bulk.trashedOne",
      "bulk.undone",
      "bulk.undoneOne",
      "bulk.unsettled",
      "editor.videoMissing",
      "jobs.checkpointCorrupt",
      "jobs.fileInUse",
      "jobs.folderAway",
      "jobs.newerVersion",
      "jobs.saveFailed",
      "storage.alreadyRegistered",
      "storage.batchNotUndoable",
      "storage.blockReverted",
      "storage.blockUnclear",
      "storage.busy",
      "storage.closeActionRunning",
      "storage.closeSaveFailed",
      "storage.closedSessionCorrupt",
      "storage.differentAlbum",
      "storage.editCorrupt",
      "storage.leftovers",
      "storage.legacySessionKept",
      "storage.newerSessionKept",
      "storage.newerVersion",
      "storage.originalsFound",
      "storage.otherSession",
      "storage.registryCorrupt",
      "storage.saveFailed",
      "storage.sessionCorrupt",
      "storage.settingsCorrupt",
      "storage.settingsNewer",
      "storage.settingsUnreadable",
      "storage.trimFinished",
      "storage.trimReturned",
      "storage.trimUnclear",
      "storage.unavailable",
      "storage.unfinishedJobs",
      "storage.unknownWorkspace",
      "storage.unreadable",
      "storage.unusedSession",
    ];

    for (const key of fromBackend) {
      expect(t("en", key), `missing English text for ${key}`).not.toBe(key);
      expect(t("es", key), `missing Spanish text for ${key}`).not.toBe(key);
    }
  });
});

describe("format", () => {
  it("replaces every occurrence of a placeholder, not just the first", () => {
    expect(format("en", "missing.key.{key}.{key}", { key: "Z" })).toBe("missing.key.Z.Z");
  });

  it("leaves placeholders it was given no value for", () => {
    expect(format("en", "undoHint", {})).toContain("{key}");
  });
});

describe("isLocale", () => {
  it("accepts the languages this build ships", () => {
    expect(isLocale("en")).toBe(true);
    expect(isLocale("es")).toBe(true);
  });

  it("rejects anything else, so a stray settings value cannot blank the UI", () => {
    expect(isLocale("fr")).toBe(false);
    expect(isLocale("")).toBe(false);
    expect(isLocale(undefined)).toBe(false);
    expect(isLocale(null)).toBe(false);
  });
});
