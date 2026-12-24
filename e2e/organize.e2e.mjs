import { readdir, readFile } from "node:fs/promises";
import { join } from "node:path";
import { expect } from "playwright/test";

import { test } from "./app.mjs";

test("opens an album and renames a file", async ({ album, launch }) => {
  const app = await launch("data");
  const before = await readdir(album);
  // Files are reviewed oldest first, and the fixtures are dated in name order.
  const original = await readFile(join(album, "IMG_0001.jpg"));

  await app.openFolder(album);
  await expect(app.page.locator("img.preview-media")).toBeVisible();
  await app.page.locator("#rename-input").fill("beach day");
  await app.page.locator("#rename-input").press("Enter");

  await expect.poll(() => readdir(album)).not.toContain("IMG_0001.jpg");
  const after = (await readdir(album)).filter((name) => /\.jpg$/i.test(name));
  const added = after.filter((name) => !before.includes(name));
  expect(added).toEqual([expect.stringMatching(/^beach day.*\.jpg$/)]);
  expect(after).toHaveLength(before.length);
  expect(await readFile(join(album, added[0]))).toEqual(original);
});
