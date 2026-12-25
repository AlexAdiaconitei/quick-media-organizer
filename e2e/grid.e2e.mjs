import { copyFile, mkdir, readdir, rename, utimes } from "node:fs/promises";
import { join } from "node:path";
import { expect } from "playwright/test";

import { makeFixtures } from "../scripts/make-fixtures.mjs";
import { test } from "./app.mjs";

/** @typedef {import("./app.mjs").App} App */

const grid = (/** @type {App} */ app) => app.page.locator(".media-grid");
const tile = (/** @type {App} */ app, /** @type {string} */ name) =>
  app.page.getByRole("option", { name: new RegExp(`^${name.replaceAll(".", "\\.")}`) });
const names = (/** @type {App} */ app) => app.page.locator(".media-tile .name").allTextContents();
const selected = (/** @type {App} */ app) =>
  app.page.locator(".media-tile.selected .name").allTextContents();
const status = (/** @type {App} */ app) => app.page.locator(".grid-view footer [role=status]");

/** Chooses in one of the drop-down lists. @param {App} app @param {string} list @param {string} option */
async function pick(app, list, option) {
  await app.page.getByRole("button", { name: list, exact: true }).click();
  await app.page.getByRole("option", { name: option, exact: true }).click();
}

/** @param {App} app */
async function openGrid(app) {
  await expect(app.page.locator(".preview-stage")).toBeVisible();
  await app.page.keyboard.press("Alt+g");
  await expect(grid(app)).toBeFocused();
}

/**
 * Two days of photos whose names, dates and sizes give different orders, and
 * a video at the end.
 *
 * @param {string} workDir
 */
async function mixedAlbum(workDir) {
  const { album } = await makeFixtures({ out: join(workDir, "mixed"), images: 5 });
  await rename(join(album, "IMG_0001.jpg"), join(album, "IMG_10.jpg"));
  await rename(join(album, "IMG_0002.jpg"), join(album, "IMG_2.jpg"));
  const nextDay = new Date("2024-01-02T12:00:00");
  await utimes(join(album, "IMG_2.jpg"), nextDay, nextDay);
  return album;
}

test("the grid keeps the place, and what it shows never changes who gets an action", async ({
  workDir,
  launch,
}) => {
  const album = await mixedAlbum(workDir);
  const app = await launch("data");
  const { page } = app;
  await app.openFolder(album);
  const name = page.locator("#rename-input");
  await expect(page.locator("img.preview-media")).toHaveAttribute("alt", "IMG_10.jpg");

  // A name half typed is still there on the way back.
  await name.fill("half");
  await openGrid(app);
  await expect(page.locator(".media-tile.cursor")).toContainText("IMG_10.jpg");
  await expect(page.locator(".day")).toHaveCount(2);
  await page.keyboard.press("g");
  await expect(name).toHaveValue("half");
  await openGrid(app);

  await pick(app, "Sort by", "Name");
  await expect
    .poll(async () => (await names(app)).slice(0, 5))
    .toEqual(["IMG_2.jpg", "IMG_0003.jpg", "IMG_0004.jpg", "IMG_0005.jpg", "IMG_10.jpg"]);
  await expect(page.locator(".day")).toHaveCount(0);

  // The file is chosen, then everything around it moves.
  await tile(app, "IMG_10.jpg").click();
  await page.getByRole("button", { name: /^Ascending/ }).click();
  await page.getByRole("searchbox").fill("img_0003");
  await expect.poll(() => names(app)).toEqual(["IMG_0003.jpg"]);
  await expect(status(app)).toContainText("1 hidden by the filters");
  await page.getByRole("searchbox").fill("img_");
  await expect(tile(app, "IMG_10.jpg")).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press("Enter");
  await expect(grid(app)).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page.locator("img.preview-media")).toHaveAttribute("alt", "IMG_10.jpg");
  await expect(name).toBeFocused();
  await expect(name).toHaveValue("half");
  await name.fill("chosen");
  await name.press("Enter");
  await expect.poll(() => readdir(album)).toContain("chosen.jpg");
  expect(await readdir(album)).not.toContain("IMG_10.jpg");
  // The queue goes on in its own order, by date, and not in that of the grid.
  await expect(page.locator("img.preview-media")).toHaveAttribute("alt", "IMG_0003.jpg");

  await openGrid(app);
  await page.getByRole("searchbox").fill("");
  await pick(app, "Pending or done", "Done");
  await expect.poll(() => names(app)).toEqual(["chosen.jpg"]);
  await pick(app, "Pending or done", "Pending");
  await pick(app, "Kind of file", "Videos");
  await expect.poll(async () => (await names(app)).length).toBe(5);
});

test("files are selected with the mouse, a box and the keyboard", async ({ workDir, launch }) => {
  const album = await mixedAlbum(workDir);
  const app = await launch("data");
  const { page } = app;
  await app.openFolder(album);
  await openGrid(app);
  await pick(app, "Kind of file", "Photos");
  await pick(app, "Sort by", "Name");
  const all = ["IMG_2.jpg", "IMG_10.jpg", "IMG_0003.jpg", "IMG_0004.jpg", "IMG_0005.jpg"];
  const order = ["IMG_2.jpg", "IMG_0003.jpg", "IMG_0004.jpg", "IMG_0005.jpg", "IMG_10.jpg"];
  await expect.poll(async () => (await names(app)).sort()).toEqual([...all].sort());
  await expect.poll(() => names(app)).toEqual(order);

  await tile(app, order[0]).click();
  await tile(app, order[2]).click({ modifiers: ["Shift"] });
  expect(await selected(app)).toEqual(order.slice(0, 3));
  await tile(app, order[1]).click({ modifiers: ["Control"] });
  expect(await selected(app)).toEqual([order[0], order[2]]);

  // A box from the middle of the second file to the middle of the third.
  const center = async (/** @type {string} */ name) => {
    const box = await tile(app, name).boundingBox();
    if (!box) throw new Error(`${name} is not on screen`);
    return [box.x + box.width / 2, box.y + box.height / 2];
  };
  const [from, to] = [await center(order[1]), await center(order[2])];
  await page.mouse.move(from[0], from[1]);
  await page.mouse.down();
  await page.mouse.move(to[0], to[1], { steps: 5 });
  await expect(page.locator(".media-grid .box")).toBeVisible();
  await page.mouse.up();
  await expect.poll(() => selected(app)).toEqual(order.slice(1, 3));

  await expect(grid(app)).toBeFocused();
  await page.keyboard.press("Home");
  expect(await selected(app)).toEqual([order[0]]);
  await page.keyboard.press("Shift+ArrowRight");
  expect(await selected(app)).toEqual(order.slice(0, 2));
  await page.keyboard.press("Control+End");
  await page.keyboard.press("Space");
  expect(await selected(app)).toEqual([order[0], order[1], order[4]]);
  await page.keyboard.press("Control+a");
  await expect(status(app)).toContainText("5 selected");
  await page.keyboard.press("Escape");
  expect(await selected(app)).toEqual([]);

  await tile(app, order[3]).dblclick();
  await expect(page.locator("img.preview-media")).toHaveAttribute("alt", order[3]);
});

test("a video of the grid opens in the editor and comes back to the same place", async ({
  workDir,
  launch,
}) => {
  const album = await mixedAlbum(workDir);
  const app = await launch("data");
  const { page } = app;
  await page.setViewportSize({ width: 900, height: 600 });
  await app.openFolder(album);
  await openGrid(app);
  await pick(app, "Sort by", "Name");
  await tile(app, "VID_0001_h264.mp4").click();
  const scrolled = () => page.locator(".files").evaluate((panel) => panel.scrollTop);
  const before = await scrolled();
  await page.keyboard.press("e");
  await expect(page.locator(".editor")).toBeVisible();
  await expect(page.locator(".timeline").first()).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(grid(app)).toBeFocused();
  expect(await selected(app)).toEqual(["VID_0001_h264.mp4"]);
  expect(Math.abs((await scrolled()) - before)).toBeLessThan(2);
});

test("5,000 files scroll smoothly with less than 300 of them in the page", async ({
  workDir,
  launch,
}) => {
  test.slow();
  const { album: source } = await makeFixtures({ out: join(workDir, "seed"), images: 20, clips: false });
  const seeds = (await readdir(source)).filter((name) => name.endsWith(".jpg"));
  const album = join(workDir, "large");
  await mkdir(album);
  const files = Array.from({ length: 5000 }, (_, index) => index);
  while (files.length > 0) {
    await Promise.all(
      files.splice(0, 100).map(async (index) => {
        const path = join(album, `IMG_${index}.jpg`);
        await copyFile(join(source, seeds[index % seeds.length]), path);
        // Forty files an hour, so there are days of every size.
        const date = new Date(Date.UTC(2024, 0, 1) + index * 90_000 * (1 + (index % 7)));
        await utimes(path, date, date);
      }),
    );
  }

  const app = await launch("data");
  const { page } = app;
  await app.openFolder(album);
  for (const [width, height] of [[900, 600], [1920, 1080]]) {
    await page.setViewportSize({ width, height });
    await openGrid(app);
    await expect(status(app)).toContainText("5000 files");
    // The worst case is the smallest size.
    await page.getByRole("slider").fill("110");
    const result = await page.evaluate(async () => {
      const panel = /** @type {HTMLElement} */ (document.querySelector(".files"));
      panel.scrollTop = 0;
      const frame = () => new Promise((done) => requestAnimationFrame(done));
      await frame();
      /** @type {number[]} */
      const frames = [];
      let most = 0;
      let last = performance.now();
      const end = last + 6000;
      while (last < end) {
        // Three screens a second, then in jumps.
        panel.scrollTop += frames.length % 60 === 0 ? 5000 : panel.clientHeight / 20;
        const now = /** @type {number} */ (await frame());
        frames.push(now - last);
        last = now;
        most = Math.max(most, document.querySelectorAll(".media-tile").length);
      }
      const sorted = [...frames].sort((a, b) => a - b);
      const total = frames.reduce((sum, time) => sum + time, 0);
      return {
        fps: (frames.length * 1000) / total,
        p95: sorted[Math.floor(sorted.length * 0.95)],
        most,
        scrolled: panel.scrollTop,
      };
    });
    console.log(`${width}×${height}`, JSON.stringify(result));
    expect(result.most).toBeGreaterThan(20);
    expect(result.most).toBeLessThan(300);
    expect(result.scrolled).toBeGreaterThan(20_000);
    expect(result.fps).toBeGreaterThanOrEqual(50);
    await expect(page.locator(".media-tile img").first()).toBeVisible();

    // The place survives a visit to the review.
    const first = (await names(app))[0];
    await page.keyboard.press("Alt+g");
    await expect(page.locator(".preview-stage")).toBeVisible();
    await page.keyboard.press("Alt+g");
    await expect.poll(async () => (await names(app))[0]).toBe(first);
    await page.keyboard.press("Alt+g");
  }
});

for (const locale of ["en", "es"]) {
  test(`pictures of the grid in ${locale}`, async ({ workDir, launch }) => {
    test.skip(!process.env.QMO_E2E_SCREENSHOTS, "only for a person to look at");
    const album = await mixedAlbum(workDir);
    const app = await launch("data", { settings: { locale, first_run_completed: true } });
    const { page } = app;
    await app.openFolder(album);
    await expect(page.locator("img.preview-media")).toBeVisible();
    await page.keyboard.press("ArrowRight");
    await page.locator("#rename-input").fill("beach");
    await page.keyboard.press("Enter");
    await expect.poll(() => readdir(album)).toContain("beach.jpg");
    await app.capture(`review-${locale}`);
    await openGrid(app);
    await page.waitForTimeout(1500);
    await app.capture(`grid-${locale}`);
    await page.keyboard.press("Home");
    await page.keyboard.press("Shift+ArrowRight");
    await page.keyboard.press("Shift+ArrowRight");
    await page.getByRole("searchbox").fill("mp4");
    await app.capture(`grid-selected-${locale}`);
    await page.getByRole("searchbox").fill("nothing");
    await app.capture(`grid-nothing-${locale}`);
    await page.getByRole("searchbox").fill("");
    await page.keyboard.press("Control+b");
    // With files already chosen it opens at the next step.
    await page.locator(".batch-steps button").first().click();
    await expect(page.locator(".batch-card .media-tile").first()).toBeVisible();
    await page.waitForTimeout(800);
    await app.capture(`batch-${locale}`);
  });
}
