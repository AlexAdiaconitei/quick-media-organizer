import {
  copyFile,
  mkdir,
  mkdtemp,
  readdir,
  rm,
  stat,
  symlink,
  truncate,
  utimes,
  writeFile,
} from "node:fs/promises";
import { join } from "node:path";
import { expect } from "playwright/test";

import { makeFixtures } from "../scripts/make-fixtures.mjs";
import { test } from "./app.mjs";

/** @typedef {import("./app.mjs").App} App */

const grid = (/** @type {App} */ app) => app.page.locator(".media-grid");
const tile = (/** @type {App} */ app, /** @type {string} */ name) =>
  app.page.getByRole("option", { name: new RegExp(`^${name.replaceAll(".", "\\.")}`) });
const folder = (/** @type {App} */ app, /** @type {string} */ name) =>
  app.page.locator(`[role=treeitem][data-folder="${name}"]`);
const status = (/** @type {App} */ app) => app.page.locator(".grid-view footer [role=status]");
const toast = (/** @type {App} */ app) => app.page.locator(".toast");

const DATE = 1_700_000_000;

/**
 * Photos called `photo_000.jpg`... each with a date of its own.
 *
 * @param {string} workDir
 * @param {number} count
 */
async function photoAlbum(workDir, count) {
  const seed = await makeFixtures({ out: join(workDir, "seed"), images: 1, clips: false });
  const source = join(seed.album, (await readdir(seed.album)).filter((name) => name.endsWith(".jpg"))[0]);
  const album = join(workDir, "bulk");
  await mkdir(album);
  for (let index = 0; index < count; index += 1) {
    const path = join(album, `photo_${String(index).padStart(3, "0")}.jpg`);
    await copyFile(source, path);
    await utimes(path, DATE + index, DATE + index);
  }
  return album;
}

/** Path, size and date of everything the user has there. @param {string} album */
async function contents(album) {
  const names = await readdir(album, { recursive: true });
  /** @type {Record<string, string>} */
  const found = {};
  for (const name of names.sort()) {
    if (name.startsWith(".quick-media-organizer")) continue;
    const info = await stat(join(album, name));
    if (info.isFile()) found[name.replaceAll("\\", "/")] = `${info.size} ${info.mtimeMs}`;
  }
  return found;
}

/** @param {App} app */
async function openGrid(app) {
  await expect(app.page.locator("#rename-input")).toBeVisible();
  await app.page.keyboard.press("Alt+g");
  await expect(grid(app)).toBeFocused();
}

/** Notes how long each frame takes from now on. @param {App} app */
async function watchFrames({ page }) {
  await page.evaluate(() => {
    const times = /** @type {number[]} */ ([]);
    /** @type {any} */ (window).frames_ = times;
    let last = performance.now();
    const next = (/** @type {number} */ now) => {
      times.push(now - last);
      last = now;
      requestAnimationFrame(next);
    };
    requestAnimationFrame(next);
  });
}

/** @param {App} app */
const slowestFrame = ({ page }) =>
  page.evaluate(() => Math.max(.../** @type {any} */ (window).frames_));

/** @param {import("playwright/test").Locator} locator */
async function center(locator) {
  const box = await locator.boundingBox();
  if (!box) throw new Error("not on screen");
  return /** @type {const} */ ([box.x + box.width / 2, box.y + box.height / 2]);
}

const settings = { locale: "en", first_run_completed: true, favorite_folders: ["best", "trips/2024"] };

test("the selection is dragged to a folder, and one undo brings it all back", async ({
  workDir,
  launch,
}) => {
  const album = await photoAlbum(workDir, 6);
  await mkdir(join(album, "family", "summer"), { recursive: true });
  // A Live Photo and the edits of another program.
  await writeFile(join(album, "photo_001.mov"), "video");
  await writeFile(join(album, "photo_001.xmp"), "edits");
  const before = await contents(album);
  const app = await launch("data", { settings });
  const { page } = app;
  await app.openFolder(album);
  await openGrid(app);

  await tile(app, "photo_001.jpg").click();
  await tile(app, "photo_003.jpg").click({ modifiers: ["Shift"] });
  await expect(status(app)).toContainText("3 selected");
  const from = await center(tile(app, "photo_002.jpg"));
  const family = await center(folder(app, "family"));

  // Escape leaves everything as it was, with the button still down.
  await page.mouse.move(...from);
  await page.mouse.down();
  await page.mouse.move(...family, { steps: 8 });
  await expect(folder(app, "family")).toHaveClass(/over/);
  await expect(page.locator(".carried")).toContainText("Move 3");
  await page.keyboard.press("Escape");
  await expect(page.locator(".carried")).toHaveCount(0);
  await page.mouse.up();
  await expect(status(app)).toContainText("3 selected");
  expect(await contents(album)).toEqual(before);

  // Waiting over a folder opens it.
  await page.mouse.move(...from);
  await page.mouse.down();
  await page.mouse.move(...family, { steps: 8 });
  await expect(folder(app, "family/summer")).toBeVisible();
  await page.mouse.move(...(await center(folder(app, "family/summer"))), { steps: 4 });
  await page.mouse.up();
  await expect(toast(app)).toContainText("3 files moved to family/summer");
  expect((await readdir(join(album, "family", "summer"))).sort()).toEqual([
    "photo_001.jpg",
    "photo_001.mov",
    "photo_001.xmp",
    "photo_002.jpg",
    "photo_003.jpg",
  ]);
  await expect(status(app)).toContainText("3 files");
  await expect(grid(app)).toBeFocused();

  await page.keyboard.press("Control+z");
  await expect(toast(app)).toContainText("3 files are back");
  expect(await contents(album)).toEqual(before);
  await expect(status(app)).toContainText("6 files");

  // Dropping them anywhere else does nothing.
  await tile(app, "photo_000.jpg").click();
  await page.mouse.move(...(await center(tile(app, "photo_000.jpg"))));
  await page.mouse.down();
  await page.mouse.move(...(await center(tile(app, "photo_005.jpg"))), { steps: 5 });
  await expect(page.locator(".carried")).toBeVisible();
  await page.mouse.up();
  await expect(page.locator(".carried")).toHaveCount(0);
  expect(await contents(album)).toEqual(before);

  // With nothing selected, a click on a folder only opens it.
  await page.keyboard.press("Escape");
  await expect(status(app)).toContainText("6 files");
  await folder(app, "family").click();
  await expect(folder(app, "family")).toHaveAttribute("aria-expanded", "false");
  expect(await contents(album)).toEqual(before);
});

test("everything can be done with the keyboard alone", async ({ workDir, launch }) => {
  const album = await photoAlbum(workDir, 5);
  await mkdir(join(album, "family", "summer"), { recursive: true });
  const before = await contents(album);
  const app = await launch("data", { settings });
  const { page } = app;
  const { keyboard } = page;
  const undo = async () => {
    await keyboard.press("Control+z");
    await expect(toast(app)).toContainText("Undone");
    await expect.poll(() => contents(album)).toEqual(before);
    await expect(status(app)).toContainText("5 files");
  };
  await app.openFolder(album);
  await openGrid(app);

  // To a folder of the panel.
  await keyboard.press("Home");
  await keyboard.press("Shift+ArrowRight");
  await keyboard.press("Shift+Tab");
  const focused = page.locator(":focus");
  await expect(focused).toHaveAttribute("role", "treeitem");
  await keyboard.press("End");
  await expect(focused).toHaveAttribute("data-folder", "family");
  await keyboard.press("ArrowRight");
  await keyboard.press("ArrowRight");
  await expect(focused).toHaveAttribute("data-folder", "family/summer");
  // Neither deletes nor opens what is selected behind.
  await keyboard.press("Delete");
  await expect(page.getByRole("alertdialog")).toHaveCount(0);
  await keyboard.press("Enter");
  await expect(toast(app)).toContainText("2 files moved to family/summer");
  await keyboard.press("Escape");
  await expect(grid(app)).toBeFocused();
  await undo();

  // To a favorite one, which did not exist.
  await keyboard.press("Control+a");
  await keyboard.press("2");
  await expect(toast(app)).toContainText("5 files moved to trips/2024");
  expect(await readdir(join(album, "trips", "2024"))).toHaveLength(5);
  await undo();
  expect(await readdir(album)).not.toContain("trips");

  // To a new one. Digits are only text there.
  await keyboard.press("Home");
  await keyboard.press("m");
  await expect(page.getByRole("dialog")).toContainText("Move 1 file");
  await keyboard.type("new 12");
  await keyboard.press("Enter");
  await expect(toast(app)).toContainText("1 file moved to new 12");
  await expect(grid(app)).toBeFocused();
  await undo();

  // Names with a counter.
  await keyboard.press("Control+a");
  await keyboard.press("F2");
  await keyboard.type("trip");
  const names = page.getByRole("region", { name: "New names" });
  await expect(names).toContainText("trip_005.jpg");
  expect(await contents(album)).toEqual(before);
  await keyboard.press("Enter");
  await expect(toast(app)).toContainText("5 files renamed");
  expect(Object.keys(await contents(album))).toEqual(
    [1, 2, 3, 4, 5].map((number) => `trip_00${number}.jpg`),
  );
  await expect(status(app)).toContainText("5 selected");
  await undo();

  // Deleting several asks, and Enter alone is not a yes.
  await keyboard.press("Control+a");
  await keyboard.press("Delete");
  const question = page.getByRole("alertdialog");
  await expect(question).toContainText("Move 5 files to _deleted?");
  await expect(question.getByRole("button", { name: "Cancel" })).toBeFocused();
  await keyboard.press("Enter");
  await expect(question).toHaveCount(0);
  expect(await contents(album)).toEqual(before);
  await keyboard.press("Delete");
  await expect(question).toBeVisible();
  await keyboard.press("Tab");
  await keyboard.press("Enter");
  await expect(toast(app)).toContainText("5 files moved to _deleted");
  expect(await readdir(join(album, "_deleted"))).toHaveLength(5);
  await keyboard.press("Control+z");
  await expect.poll(() => contents(album)).toEqual(before);
  await expect(grid(app)).toBeFocused();

  // What the filters hide still counts, and is said.
  await keyboard.press("Control+a");
  await keyboard.press("Control+f");
  await keyboard.type("photo_001");
  await keyboard.press("Enter");
  await expect(status(app)).toContainText("4 hidden by the filters");
  await keyboard.press("1");
  await expect(question).toContainText("Move 5 files to \"best\"? 4 of the selected files are hidden");
  await keyboard.press("Escape");
  expect(await contents(album)).toEqual(before);

  // The selection goes to the batch, and is still there on the way back.
  await keyboard.press("Control+b");
  await expect(page.locator(".batch-view .media-tile.selected")).toHaveCount(5);
  await expect(grid(app)).toBeFocused();
  await keyboard.press("Escape");
  await expect(page.locator(".grid-view .media-grid")).toBeFocused();
});

test("the keys of the favorites move the file under review, but never while typing", async ({
  workDir,
  launch,
}) => {
  const album = await photoAlbum(workDir, 4);
  const app = await launch("data", { settings });
  const { page } = app;
  await app.openFolder(album);
  const name = page.locator("#rename-input");
  await expect(name).toBeFocused();
  await page.keyboard.press("1");
  await expect(name).toHaveValue("1");
  expect(await readdir(album)).not.toContain("best");

  await name.fill("");
  await page.locator(".preview-stage").click();
  await name.evaluate((field) => field.blur());
  await page.keyboard.press("1");
  await expect(toast(app)).toContainText("1 file moved to best");
  // The next one does not end up typed as a name.
  await page.keyboard.press("2");
  await expect(toast(app)).toContainText("1 file moved to trips/2024");
  await expect(name).toHaveValue("");
  expect(await readdir(join(album, "best"))).toEqual(["photo_000.jpg"]);
  expect(await readdir(join(album, "trips", "2024"))).toEqual(["photo_001.jpg"]);
  await page.keyboard.press("Control+z");
  await expect(page.locator("img.preview-media")).toHaveAttribute("alt", "photo_001.jpg");
});

test("many files show their progress, can be stopped, and survive the app being killed", async ({
  workDir,
  launch,
}) => {
  test.slow();
  const album = await photoAlbum(workDir, 5000);
  const before = await contents(album);
  const app = await launch("data", { settings });
  const { page } = app;
  await app.openFolder(album);
  await openGrid(app);
  await page.keyboard.press("Control+a");
  await expect(status(app)).toContainText("5000 selected");

  await watchFrames(app);
  await page.keyboard.press("1");
  const progress = page.getByRole("dialog", { name: "Moving files…" });
  await expect(progress).toBeVisible();
  await expect(progress).toContainText("of 5000 files");
  await page.keyboard.press("Escape");
  await expect(toast(app)).toContainText("Cancelled", { timeout: 60_000 });
  const slowest = await slowestFrame(app);
  console.log("slowest frame", Math.round(slowest), "ms");
  expect(slowest).toBeLessThan(500);
  expect(await contents(album)).toEqual(before);
  await expect(status(app)).toContainText("5000 selected");
  await expect(grid(app)).toBeFocused();

  await page.keyboard.press("1");
  await expect(progress).toBeVisible();
  await expect.poll(() => readdir(join(album, "best")).then((names) => names.length)).toBeGreaterThan(5);
  await app.close();
  const halfway = (await readdir(join(album, "best"))).length;
  console.log("killed with", halfway, "of 5000 moved");
  expect(halfway).toBeLessThan(5000);

  const again = await launch("data");
  await again.page.keyboard.press("Enter");
  await expect(again.page.locator("#rename-input")).toBeVisible({ timeout: 60_000 });
  await expect(toast(again)).toContainText("Every one is back where it was");
  expect(await contents(album)).toEqual(before);
});

/** Needs a folder on a disk other than the one of the temporary files. */
test("a large video on its way to another disk shows its progress and can be stopped", async ({
  workDir,
  launch,
}) => {
  const otherDisk = process.env.QMO_E2E_OTHER_DISK;
  test.skip(!otherDisk, "QMO_E2E_OTHER_DISK is not set");
  test.slow();
  const album = await photoAlbum(workDir, 2);
  const video = join(album, "video.mp4");
  await writeFile(video, "");
  await truncate(video, 2 ** 30);
  await utimes(video, DATE, DATE);
  const before = await contents(album);
  const deleted = await mkdtemp(join(String(otherDisk), "qmo-e2e-"));
  const app = await launch("data", { settings });
  try {
    await symlink(deleted, join(album, "_deleted"), "junction");
    const { page } = app;
    await app.openFolder(album);
    await openGrid(app);
    await page.keyboard.press("Control+a");
    await page.keyboard.press("Delete");
    await watchFrames(app);
    await page.getByRole("button", { name: "Delete 3" }).click();
    const progress = page.getByRole("dialog", { name: "Moving files…" });
    await expect(progress).toBeVisible();
    const bar = progress.getByRole("progressbar");
    const value = () => bar.evaluate((/** @type {HTMLProgressElement} */ bar) => bar.value);
    // It advances within one file.
    await expect.poll(async () => (await value()) % 1).toBeGreaterThan(0);
    const first = await value();
    await expect.poll(value).toBeGreaterThan(first);
    expect(Math.floor(await value())).toBe(Math.floor(first));

    const asked = Date.now();
    await progress.getByRole("button", { name: "Cancel" }).click();
    await expect(toast(app)).toContainText("Cancelled");
    console.log("stopped after", Date.now() - asked, "ms at", first.toFixed(2), "of 3 files");
    const slowest = await slowestFrame(app);
    console.log("slowest frame", Math.round(slowest), "ms");
    expect(slowest).toBeLessThan(500);
    expect(await readdir(deleted)).toEqual([]);
    expect(await contents(album)).toEqual(before);

    // The whole way there and back.
    await page.keyboard.press("Delete");
    await page.getByRole("button", { name: "Delete 3" }).click();
    await expect(toast(app)).toContainText("3 files", { timeout: 60_000 });
    expect((await readdir(deleted)).length).toBe(3);
    await page.keyboard.press("Control+z");
    await expect.poll(() => readdir(deleted), { timeout: 60_000 }).toEqual([]);
    await expect(progress).toBeHidden({ timeout: 60_000 });
    expect(await contents(album)).toEqual(before);
  } finally {
    await app.close();
    await rm(deleted, { recursive: true, force: true });
    await rm(video, { force: true });
  }
});

for (const locale of ["en", "es"]) {
  test(`pictures of the bulk actions in ${locale}`, async ({ workDir, launch }) => {
    test.skip(!process.env.QMO_E2E_SCREENSHOTS, "only for a person to look at");
    const album = await photoAlbum(workDir, 14);
    await mkdir(join(album, "familia", "verano en la playa con los primos"), { recursive: true });
    await mkdir(join(album, "viajes", "2024"), { recursive: true });
    await writeFile(join(album, "photo_001.xmp"), "edits");
    const app = await launch("data", {
      settings: { ...settings, locale, favorite_folders: ["familia", "viajes/2024"] },
    });
    const { page } = app;
    await app.openFolder(album);
    await openGrid(app);
    await page.waitForTimeout(800);
    await app.capture(`panel-${locale}`);
    await page.keyboard.press("Home");
    await page.keyboard.press("Shift+ArrowRight");
    await page.keyboard.press("Shift+ArrowRight");
    await app.capture(`selected-${locale}`);
    await app.capture(`drag-${locale}`, async () => {
      await page.keyboard.press("Escape");
      await page.mouse.up();
      if (!(await page.locator(".media-tile.selected").count())) await page.keyboard.press("Control+a");
      await page.mouse.move(...(await center(tile(app, "photo_001.jpg"))));
      await page.mouse.down();
      await page.mouse.move(...(await center(folder(app, "viajes/2024").first())), { steps: 5 });
    });
    await page.keyboard.press("Escape");
    await page.mouse.up();
    await page.keyboard.press("F2");
    await page.keyboard.type("playa");
    await expect(page.locator(".names li")).toHaveCount(14);
    await app.capture(`rename-${locale}`);
    await page.keyboard.press("Escape");
    await page.getByRole("searchbox").fill("photo_000");
    await page.keyboard.press("Enter");
    await page.keyboard.press("Delete");
    await expect(page.getByRole("alertdialog")).toBeVisible();
    await app.capture(`confirm-${locale}`);
    await page.keyboard.press("Escape");
    await page.keyboard.press("m");
    await app.capture(`choose-${locale}`);
    await page.keyboard.press("Escape");
  });
}
