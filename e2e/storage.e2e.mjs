import { mkdir, readdir, readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { expect } from "playwright/test";

import { test } from "./app.mjs";

const OLD_BACKUP = "clip_20260811_194200_120000000.mp4";
const REPLACING = ".qmo-replacing-20260811_194200_120000000-lost.jpg";

test("the storage section frees what no undo needs and recovers originals", async ({ album, launch }) => {
  const backups = join(album, ".quick-media-organizer", "trim-backups");
  await mkdir(backups, { recursive: true });
  await writeFile(join(backups, OLD_BACKUP), "x".repeat(2048));
  await writeFile(join(album, REPLACING), "the only copy");

  const app = await launch("storage");
  const { page } = app;
  await app.openFolder(album);
  await expect(page.getByText("Files from an interrupted operation were found")).toBeVisible();
  // Opening the album moved it to where backups go now.
  expect(await readdir(join(album, ".quick-media-organizer"))).toEqual(["backups"]);

  await page.getByRole("button", { name: "Options", exact: true }).click();
  await page.getByRole("button", { name: /^Storage/ }).click();
  await page.getByRole("button", { name: "Recover", exact: true }).click();
  await expect(page.getByText("Recovered files: 1")).toBeVisible();
  expect(await readFile(join(album, "lost.jpg"), "utf8")).toBe("the only copy");

  await page.getByRole("button", { name: "Delete backups..." }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "OK" }).click();
  await expect(page.getByText("There are no backups.")).toBeVisible();
  expect(await readdir(album)).not.toContain(".quick-media-organizer");

  await page.getByRole("button", { name: "Clear cache" }).click();
  await expect(page.getByText(/^Cache cleared/)).toBeVisible();
});
