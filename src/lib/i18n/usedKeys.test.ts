import { expect, it } from "vitest";

import { messages } from "./index";

const sources = import.meta.glob<string>(["/src/**/*.svelte", "/src/**/*.ts", "!/src/**/*.test.ts"], {
  query: "?raw",
  import: "default",
  eager: true,
});

const find = (locale: "en" | "es", key: string): unknown =>
  key.split(".").reduce<unknown>((table, name) => (table as Record<string, unknown> | undefined)?.[name], messages[locale]);

/// The names of shortcuts look like keys, and are not.
const withoutIds = (code: string) => code.replace(/\bid: "[^"]*"/g, "");

/// Written whole, wherever it is: in a call, in a table or as an argument. The
/// ones without a group are only told apart when they are given to a function.
function keysIn(code: string): string[] {
  const dotted = [...code.matchAll(/(["'`])([a-z]\w*(?:\.\w+)+)\1/gi)].map((match) => match[2]);
  const given = [...code.matchAll(/\b(?:t|format|translate)\(\s*[\w.#]+,\s*(["'])(\w+)\1/g)].map((match) => match[2]);
  return [...dotted.filter((key) => key.split(".")[0] in messages.en), ...given];
}

/// The start of a key that ends in a value, as in `grid.sort.${sort}`.
function groupsIn(code: string): string[] {
  return [...code.matchAll(/`([a-z]\w*(?:\.\w+)*)\.\$\{/gi)]
    .map((match) => match[1])
    .filter((group) => group.split(".")[0] in messages.en);
}

it("has a text for every key that the interface names", () => {
  const missing = Object.entries(sources).flatMap(([file, source]) => {
    const code = withoutIds(source);
    return (["en", "es"] as const).flatMap((locale) => [
      ...keysIn(code).filter((key) => typeof find(locale, key) !== "string"),
      ...groupsIn(code).filter((group) => typeof find(locale, group) !== "object"),
    ].map((key) => `${file}: ${key} (${locale})`));
  });

  expect(Object.keys(sources).length).toBeGreaterThan(50);
  expect(missing).toEqual([]);
});
