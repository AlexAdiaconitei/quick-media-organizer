import { execFile } from "node:child_process";
import { mkdir, readdir, readFile, stat, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { promisify } from "node:util";
import { expect } from "playwright/test";

import { test } from "./app.mjs";

const run = promisify(execFile);
const OLD_BACKUP = "clip_20260811_194200_120000000.mp4";
const REPLACING = ".qmo-replacing-20260811_194200_120000000-lost.jpg";
/** As a computer that cannot play HEVC: the app makes a light version. */
const WITHOUT_HEVC = "--disable-accelerated-video-decode";

const TEXTS = {
  en: {
    options: "Options",
    storage: /^Storage/,
    recover: "Recover",
    recovered: "Recovered files: 1",
    remove: "Delete backups...",
    confirm: "Delete backups",
    cancel: "Cancel",
    none: "There are no backups.",
    sort: "Sort order",
    home: /Home/,
  },
  es: {
    options: "Opciones",
    storage: /^Almacenamiento/,
    recover: "Recuperar",
    recovered: "Archivos recuperados: 1",
    remove: "Borrar copias...",
    confirm: "Borrar copias",
    cancel: "Cancelar",
    none: "No hay copias.",
    sort: "Orden",
    home: /Inicio/,
  },
};

for (const [locale, text] of Object.entries(TEXTS)) {
  test(`the storage section frees what no undo needs and recovers originals (${locale})`, async ({ album, launch }) => {
    const folder = join(album, ".quick-media-organizer");
    await mkdir(join(folder, "trim-backups"), { recursive: true });
    await writeFile(join(folder, "trim-backups", OLD_BACKUP), "x".repeat(2048));
    await writeFile(join(album, REPLACING), "the only copy");

    const app = await launch(`storage-${locale}`, { settings: { locale, first_run_completed: true } });
    const { page } = app;
    const button = (/** @type {string | RegExp} */ name) => page.getByRole("button", { name, exact: true });
    const details = page.locator("#storage-details");
    const scrollTo = (/** @type {string | RegExp} */ name) => () => button(name).first().scrollIntoViewIfNeeded();

    await app.openFolder(album);
    await expect(page.locator(".toast")).toContainText("1");
    // Opening the album moved it to where backups go now.
    expect(await readdir(folder)).toEqual(["backups"]);

    // Also without any album open.
    await page.locator("header").getByRole("button", { name: text.home }).click();
    await button(text.options).click();
    const options = page.getByRole("dialog");
    await expect(options.getByText(text.sort, { exact: true })).toHaveCount(0);
    await button(text.storage).click();
    await expect(details).toBeVisible();
    await app.capture(`storage-home-${locale}`, scrollTo(text.storage));
    await app.capture(`storage-backups-${locale}`, scrollTo(text.remove));

    await button(text.recover).click();
    await expect(page.getByText(text.recovered)).toBeVisible();
    expect(await readFile(join(album, "lost.jpg"), "utf8")).toBe("the only copy");

    // Enter, twice in a row, cannot delete an original for good.
    const question = page.getByRole("alertdialog");
    await button(text.remove).focus();
    await page.keyboard.press("Enter");
    await expect(question.getByRole("button", { name: text.cancel })).toBeFocused();
    await app.capture(`storage-confirm-${locale}`);
    await page.keyboard.press("Enter");
    await expect(question).toBeHidden();
    await expect(button(text.remove)).toBeEnabled();
    expect(await readdir(join(folder, "backups"))).toEqual([OLD_BACKUP]);

    await button(text.remove).click();
    await question.getByRole("button", { name: text.confirm }).click();
    await expect(page.getByText(text.none)).toBeVisible();
    expect(await readdir(album)).not.toContain(".quick-media-organizer");
    await app.capture(`storage-empty-${locale}`, scrollTo(text.storage));
  });
}

test("clearing the cache does not stop the video on screen", async ({ workDir, launch }) => {
  const album = join(workDir, "album");
  await mkdir(album);
  await run("ffmpeg", [
    "-v", "error", "-f", "lavfi", "-i", "testsrc2=size=960x540:rate=30:duration=60",
    "-c:v", "libx265", "-preset", "ultrafast", "-tag:v", "hvc1", "-x265-params", "log-level=error",
    "-pix_fmt", "yuv420p", join(album, "match.mp4"),
  ]);
  const app = await launch("data", { browserArguments: WITHOUT_HEVC });
  const { page } = app;
  await app.openFolder(album);
  const hint = page.locator(".video-preview-hint");
  await expect(hint).toContainText("%");
  const video = () =>
    page.evaluate(() => {
      const video = /** @type {HTMLVideoElement} */ (document.querySelector("video"));
      return { time: video.currentTime, error: video.error?.message ?? null };
    });

  // Something of another video, which nobody is watching.
  const previews = join(app.dataDir, "cache", "previews");
  const other = join(previews, "0123456789abcdef.mp4");
  await writeFile(other, "old");

  const clear = async () => {
    await page.getByRole("button", { name: "Clear cache" }).click();
    await expect(page.getByText(/^Cache cleared/)).toBeVisible();
    // It goes away by itself.
    await expect(page.getByText(/^Cache cleared/)).toHaveCount(0);
  };
  await page.evaluate(() => document.querySelector("video")?.play());
  await page.getByRole("button", { name: "Options", exact: true }).click();
  await page.getByRole("button", { name: /^Storage/ }).click();
  // While it is being made, and once it is.
  await clear();
  await expect(stat(other)).rejects.toThrow();
  await expect(hint).toHaveText(/^Light version \(540p\)\. The/, { timeout: 60_000 });
  const before = (await video()).time;
  await page.getByRole("button", { name: "Clear cache" }).click();
  await expect.poll(() => video().then(({ time }) => time)).toBeGreaterThan(before + 1);

  // Including the parts that the window had not asked for yet.
  for (const time of [50, 5, 30]) {
    await page.evaluate((time) => {
      const video = /** @type {HTMLVideoElement} */ (document.querySelector("video"));
      video.currentTime = time;
      void video.play();
    }, time);
    await expect.poll(() => video().then(({ time }) => time)).toBeGreaterThan(time + 0.5);
    expect((await video()).error).toBeNull();
  }
});
