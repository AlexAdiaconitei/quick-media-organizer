import { cp, readdir, readFile } from "node:fs/promises";
import { join } from "node:path";
import { expect } from "playwright/test";

import { test } from "./app.mjs";

test("two instances with their own data do not affect each other", async ({
  workDir,
  album,
  launch,
}) => {
  const otherAlbum = join(workDir, "other-album");
  await cp(album, otherAlbum, { recursive: true });

  const [first, second] = await Promise.all([launch("first"), launch("second")]);
  expect(first.port).not.toBe(second.port);

  await first.openFolder(album);
  await second.openFolder(otherAlbum);
  await expect(first.page.locator("#rename-input")).toBeVisible();
  await expect(second.page.locator("#rename-input")).toBeVisible();
  await expect.poll(async () => (await second.settings()).last_folder_path).toBe(otherAlbum);

  const secondSettings = await readFile(join(second.dataDir, "settings.json"), "utf8");
  const secondFiles = await readdir(otherAlbum);

  await first.page.getByRole("button", { name: "Options", exact: true }).click();
  await first.page.getByRole("button", { name: "Español", exact: true }).click();
  await first.page.keyboard.press("Escape");
  await expect.poll(async () => (await first.settings()).locale).toBe("es");
  await first.page.locator("#rename-input").fill("only first");
  await first.page.locator("#rename-input").press("Enter");
  await expect.poll(() => readdir(album)).toContainEqual(expect.stringContaining("only first"));
  expect((await first.settings()).last_folder_path).toBe(album);

  expect(await readFile(join(second.dataDir, "settings.json"), "utf8")).toBe(secondSettings);
  expect(await readdir(otherAlbum)).toEqual(secondFiles);

  // Closing one must not take the other's webview down with it.
  await first.close();
  await second.page.locator("#rename-input").fill("second still works");
  await second.page.locator("#rename-input").press("Enter");
  await expect
    .poll(() => readdir(otherAlbum))
    .toContainEqual(expect.stringContaining("second still works"));
});

test("the webview profile lives in the data folder", async ({ launch }) => {
  const app = await launch("data");
  expect(await readdir(join(app.dataDir, "webview"))).toContain("EBWebView");
});

test("WEBVIEW2_USER_DATA_FOLDER moves the webview profile", async ({ workDir, launch }) => {
  const profile = join(workDir, "profile");
  const app = await launch("data", { env: { WEBVIEW2_USER_DATA_FOLDER: profile } });
  expect(await readdir(profile)).toContain("EBWebView");
  expect(await readdir(app.dataDir)).not.toContain("webview");
});
