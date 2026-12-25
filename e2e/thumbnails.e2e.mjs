import { copyFile, readdir, utimes, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { expect } from "playwright/test";

import { makeFixtures } from "../scripts/make-fixtures.mjs";
import { test } from "./app.mjs";

const TILED_HEIC = join(import.meta.dirname, "../src-tauri/src/thumbnails/fixtures/tiled.heic");

/** @param {import("playwright/test").Locator} image */
const naturalSize = (image) =>
  image.evaluate((/** @type {HTMLImageElement} */ { naturalWidth, naturalHeight }) => [
    naturalWidth,
    naturalHeight,
  ]);

// WebView2 cannot decode HEIC, with or without the Windows extensions.
test("shows a HEIC photo whole", async ({ album, launch }) => {
  await copyFile(TILED_HEIC, join(album, "IMG_0000.heic"));
  const oldest = new Date("2020-01-01");
  await utimes(join(album, "IMG_0000.heic"), oldest, oldest);

  const app = await launch("data");
  await app.openFolder(album);

  const photo = app.page.getByRole("img", { name: "IMG_0000.heic" });
  await expect(photo).toBeVisible();
  await expect.poll(() => naturalSize(photo)).toEqual([2048, 1400]);
  await expect(app.page.locator(".metadata-panel")).toContainText("2048×1400");
});

test("the batch grid shows a small image of every kind of file", async ({ workDir, launch }) => {
  const { album } = await makeFixtures({ out: join(workDir, "clips"), images: 2 });
  await copyFile(TILED_HEIC, join(album, "IMG_0003.heic"));
  await writeFile(join(album, "IMG_0004.jpg"), "not a photo");

  const app = await launch("data");
  await app.openFolder(album);
  await expect(app.page.locator(".preview-stage")).toBeVisible();
  // Only what fits on the screen is made.
  await app.page.setViewportSize({ width: 1320, height: 1600 });
  await app.page.keyboard.press("Control+b");

  const tile = (/** @type {string} */ name) => app.page.locator(".media-tile", { hasText: name });
  for (const name of await readdir(album)) {
    if (name === "IMG_0004.jpg" || name.startsWith(".")) continue;
    const image = tile(name).locator("img");
    await expect(image, name).toBeVisible();
    await expect.poll(async () => Math.max(...(await naturalSize(image))), name).toBeLessThanOrEqual(400);
  }
  await expect(tile("IMG_0004.jpg")).toContainText("Cannot be read");
  // Recorded upright: the small copy has to be too.
  const [width, height] = await naturalSize(tile("VID_0004_rotated.mp4").locator("img"));
  expect(height).toBeGreaterThan(width);
});
