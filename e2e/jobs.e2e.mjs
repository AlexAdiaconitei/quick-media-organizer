import { execFile } from "node:child_process";
import { mkdir, readdir, rename, utimes } from "node:fs/promises";
import { join } from "node:path";
import { promisify } from "node:util";
import { expect } from "playwright/test";

import { test } from "./app.mjs";

const run = promisify(execFile);

/** Slow on purpose, and without a graphics card. */
const SLOW = {
  video: { codec: "h265", speed_preset: "veryslow", max_height: null, hardware_acceleration: "software" },
  output: { mode: "subfolder", name: "_optimized" },
  skip_if_larger: false,
  skip_if_savings_below_pct: null,
};

const TEXT = {
  en: {
    inUse: "A job is using “a.mp4”",
    optimizeTab: "Optimize",
    optimize: "Optimize now",
    background: "Run in background",
    close: "Close",
    cancel: "Cancel a.mp4",
    waiting: "Waiting for the job before it",
    batch: "Batch optimize",
    away: "Disk not available",
    retry: "Try again",
    stillAway: "is still not available",
    homeWaits: "is waiting for its disk",
    left: / · \d+% · .*× speed · .* left/,
  },
  es: {
    inUse: "Un trabajo está usando «a.mp4»",
    optimizeTab: "Optimizar",
    optimize: "Optimizar ahora",
    background: "Seguir en segundo plano",
    close: "Cerrar",
    cancel: "Cancelar a.mp4",
    waiting: "Esperando a que termine el trabajo anterior",
    batch: "Optimizar en lote",
    away: "Disco no disponible",
    retry: "Reintentar",
    stillAway: "sigue sin estar disponible",
    homeWaits: "está esperando a su disco",
    left: / · \d+% · velocidad .*× · quedan /,
  },
};

/** @param {string} folder Its files are reviewed in the order of their names. */
async function makeAlbum(folder) {
  await mkdir(folder);
  const files = ["a.mp4", "b.mp4", "c.jpg", "d.jpg"];
  const source = (/** @type {string} */ options) => ["-v", "error", "-f", "lavfi", "-i", options];
  await Promise.all([
    run("ffmpeg", [...source("testsrc2=size=1920x1080:rate=30:duration=40"),
      "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", join(folder, files[0])]),
    run("ffmpeg", [...source("testsrc2=size=640x360:rate=30:duration=20"),
      "-c:v", "libx264", "-g", "30", "-pix_fmt", "yuv420p", join(folder, files[1])]),
    ...files.slice(2).map((name) =>
      run("ffmpeg", [...source("testsrc2=size=1600x1200"), "-frames:v", "1", "-q:v", "1", join(folder, name)]),
    ),
  ]);
  for (const [index, name] of files.entries()) {
    const date = new Date(Date.UTC(2024, 0, 1, 10, index));
    await utimes(join(folder, name), date, date);
  }
}

/**
 * Set QMO_SHOTS to a folder to keep them.
 *
 * @param {import("playwright/test").Page} page @param {string} name
 */
async function takePictures(page, name) {
  if (!process.env.QMO_SHOTS) return;
  await mkdir(process.env.QMO_SHOTS, { recursive: true });
  for (const [width, height] of [[900, 600], [1320, 900]]) {
    await page.setViewportSize({ width, height });
    await page.screenshot({ path: join(process.env.QMO_SHOTS, `${name}-${width}.png`) });
  }
}

for (const [locale, text] of Object.entries(TEXT)) {
  test(`organizes while jobs wait in a queue (${locale})`, async ({ workDir, launch }) => {
    const album = join(workDir, "album");
    await makeAlbum(album);
    const app = await launch("data", { settings: { locale, first_run_completed: true } });
    const { page } = app;
    /** @param {string} command @param {object} args */
    const invoke = (command, args) =>
      page.evaluate(
        ([command, args]) => /** @type {any} */ (window).__TAURI_INTERNALS__.invoke(command, args),
        /** @type {const} */ ([command, args]),
      );
    const picture = (/** @type {string} */ name) => takePictures(page, `${name}-${locale}`);
    const button = (/** @type {string} */ name) => page.getByRole("button", { name, exact: true });
    await app.openFolder(album);
    await expect(page.locator(".preview-panel video")).toBeVisible();

    await invoke("start_batch_job", { paths: [join(album, "a.mp4")], settings: SLOW });
    await invoke("start_cut_job", {
      request: {
        source: join(album, "b.mp4"),
        keep: [{ start_ms: 5000, end_ms: 15000 }],
        output: "joined",
        precision: { mode: "keyframe" },
        destination: { mode: "sibling" },
      },
    });

    // The one in use stays; the next one can be renamed.
    await page.keyboard.press("Control+d");
    await expect(page.getByText(text.inUse)).toBeVisible();
    await picture("job-in-use");
    expect(await readdir(album)).toContain("a.mp4");
    await page.keyboard.press("ArrowRight");
    await page.keyboard.press("ArrowRight");
    await expect(page.locator("img.preview-media")).toBeVisible();
    await page.locator("#rename-input").fill("beach");
    await page.locator("#rename-input").press("Enter");
    await expect.poll(() => readdir(album)).toContain("beach.jpg");

    // Another one, from the panel.
    await page.getByRole("tab", { name: text.optimizeTab }).click();
    await button(text.optimize).click();
    await expect(page.locator(".job-queue li")).toHaveCount(3);
    await expect(page.getByText(text.waiting)).toBeVisible();
    await picture("queued");
    await page.locator(".job-queue .job").first().click();
    await expect(page.locator(".batch-pace")).toHaveText(text.left, { timeout: 60_000 });
    await picture("running");

    // Cancelling the first one leaves the others alone.
    await button(text.cancel).click();
    await expect.poll(() => readdir(album)).toContain("b_cut.mp4");
    await expect.poll(() => readdir(join(album, "_optimized"))).toEqual(["d.jpg"]);
    await expect(page.locator(".job-queue")).toBeHidden();
    await picture("cancelled");
    await page.locator(".batch-actions").getByRole("button", { name: text.close }).click();

    // The new video is in the queue, and the photo is still the one on screen.
    const state = await invoke("get_state", {});
    expect([state.item.file_name, state.total]).toEqual(["d.jpg", 5]);
    expect((await readdir(album)).filter((name) => name.startsWith(".trim-tmp"))).toEqual([]);
  });
}

test("a job goes on after the app is closed halfway", async ({ workDir, launch }) => {
  const album = join(workDir, "album");
  await makeAlbum(album);
  const settings = { locale: "en", first_run_completed: true };
  const first = await launch("data", { settings });
  await first.openFolder(album);
  await expect(first.page.locator(".preview-panel video")).toBeVisible();
  await first.page.evaluate(
    ([paths, settings]) =>
      /** @type {any} */ (window).__TAURI_INTERNALS__.invoke("start_batch_job", { paths, settings }),
    /** @type {const} */ ([
      [join(album, "a.mp4"), join(album, "c.jpg")],
      { ...SLOW, video: { ...SLOW.video, speed_preset: "ultrafast" }, concurrency: 1 },
    ]),
  );
  const outputs = () => readdir(join(album, "_optimized")).catch(() => []);
  await expect.poll(outputs).toEqual([expect.stringMatching(/^\.qmo-tmp-/)]);
  await first.close();

  await launch("data");
  await expect
    .poll(outputs, { timeout: 90_000 })
    .toEqual(["a.mp4", "c.jpg"]);
  await expect.poll(() => readdir(join(workDir, "data", "jobs"))).toEqual([]);
});

for (const [locale, text] of Object.entries(TEXT)) {
  test(`a job waits for its disk (${locale})`, async ({ workDir, launch }) => {
    const album = join(workDir, "album");
    await makeAlbum(album);
    const first = await launch("data", { settings: { locale, first_run_completed: true } });
    await first.openFolder(album);
    await expect(first.page.locator(".preview-panel video")).toBeVisible();
    await first.page.evaluate(
      ([paths, settings]) =>
        /** @type {any} */ (window).__TAURI_INTERNALS__.invoke("start_batch_job", { paths, settings }),
      /** @type {const} */ ([
        [join(album, "a.mp4"), join(album, "c.jpg")],
        { ...SLOW, video: { ...SLOW.video, speed_preset: "ultrafast" }, concurrency: 1 },
      ]),
    );
    const outputs = () => readdir(join(album, "_optimized")).catch(() => []);
    await expect.poll(outputs).toEqual([expect.stringMatching(/^\.qmo-tmp-/)]);
    await first.close();

    const away = join(workDir, "away");
    await expect(() => rename(album, away)).toPass();
    // With the settings that the first run left, not those of the fixture.
    const { page } = await launch("data", { settings: undefined });
    await expect(page.locator(".home .job")).toContainText(text.homeWaits);
    await takePictures(page, `disk-away-home-${locale}`);
    await page.getByRole("button", { name: text.batch }).first().click();
    await expect(page.locator(".batch-pace")).toHaveText(text.away);
    await expect(page.locator(".batch-progress .option-hint")).toContainText(album);
    await takePictures(page, `disk-away-${locale}`);
    const retry = page.getByRole("button", { name: text.retry, exact: true });
    await retry.click();
    await expect(page.getByText(text.stillAway)).toBeVisible();
    await takePictures(page, `disk-still-away-${locale}`);

    await rename(away, album);
    await retry.click();
    await expect.poll(outputs, { timeout: 90_000 }).toEqual(["a.mp4", "c.jpg"]);
    await expect.poll(() => readdir(join(workDir, "data", "jobs"))).toEqual([]);
  });
}

for (const locale of /** @type {const} */ (["en", "es"])) {
  test(`says every folder where a batch keeps the originals, in ${locale}`, async ({ workDir, launch }) => {
    const album = join(workDir, "album");
    const folders = ["one", "two", "three"].map((name) => join(album, name));
    for (const folder of folders) {
      await mkdir(folder, { recursive: true });
      await run("ffmpeg", ["-v", "error", "-f", "lavfi", "-i", "testsrc2=size=320x240",
        "-frames:v", "1", join(folder, "photo.jpg")]);
    }
    const app = await launch("data", { settings: { locale, first_run_completed: true } });
    const { page } = app;
    await app.openFolder(album);
    // The batch takes the files that are open when it opens.
    await expect(page.locator("#rename-input")).toBeVisible();
    await page.keyboard.press("Control+b");
    await page.getByRole("button", { name: locale === "en" ? "Next" : "Siguiente", exact: true }).click();
    await page.getByText(locale === "en" ? "Replace the original files" : "Reemplazar los archivos originales").click();
    const dialog = page.getByRole("alertdialog");
    for (const folder of folders) await expect(dialog).toContainText(join(folder, ".quick-media-organizer"));
    await app.capture(`batch-backups-${locale}`);
  });
}
