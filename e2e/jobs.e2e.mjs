import { execFile } from "node:child_process";
import { mkdir, readdir, rename, utimes } from "node:fs/promises";
import { join } from "node:path";
import { promisify } from "node:util";
import { expect } from "playwright/test";

import { invoke, test } from "./app.mjs";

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
    over: "Jobs: all done",
    again: "Try again with a.mp4",
    cancel: "Cancel a.mp4",
    away: "Disk not available",
    retry: "Try again with 2 files",
    stillAway: "is still not available",
    waits: "Jobs: waiting for a disk",
    left: / · .*× speed · .* left/,
  },
  es: {
    inUse: "Un trabajo está usando «a.mp4»",
    optimizeTab: "Optimizar",
    optimize: "Optimizar ahora",
    over: "Trabajos: todo listo",
    again: "Reintentar a.mp4",
    cancel: "Cancelar a.mp4",
    away: "Disco no disponible",
    retry: "Reintentar 2 archivos",
    stillAway: "sigue sin estar disponible",
    waits: "Trabajos: esperando a un disco",
    left: / · velocidad .*× · quedan /,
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

const jobs = (/** @type {import("./app.mjs").App} */ app) => app.page.locator(".jobs-panel .job-item");
const jobsButton = (/** @type {import("./app.mjs").App} */ app) => app.page.locator(".jobs-button");

for (const [locale, text] of Object.entries(TEXT)) {
  test(`organizes while jobs wait in a queue (${locale})`, async ({ workDir, launch }) => {
    const album = join(workDir, "album");
    await makeAlbum(album);
    const app = await launch("data", { settings: { locale, first_run_completed: true } });
    const { page } = app;
    const picture = (/** @type {string} */ name) => app.capture(`${name}-${locale}`);
    const button = (/** @type {string} */ name) => page.getByRole("button", { name, exact: true });
    await app.openFolder(album);
    await expect(page.locator(".preview-panel video")).toBeVisible();

    await invoke(app, "start_batch_job", { paths: [join(album, "a.mp4")], settings: SLOW });
    await invoke(app, "start_cut_job", {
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
    // The review goes on, and the list is one click away.
    await expect(page.locator("img.preview-media")).toBeVisible();
    await jobsButton(app).click();
    await expect(jobs(app)).toHaveCount(3);
    await picture("queued");
    await jobs(app).first().locator(".job").click();
    await expect(page.locator(".batch-pace")).toHaveText(text.left, { timeout: 60_000 });
    await picture("running");

    // Cancelling the first one leaves the others alone.
    await button(text.cancel).click();
    await expect.poll(() => readdir(album)).toContain("b_cut.mp4");
    await expect.poll(() => readdir(join(album, "_optimized"))).toEqual(["d.jpg"]);
    await expect(jobsButton(app)).toHaveAccessibleName(text.over);
    await picture("cancelled");
    // What was cancelled can be asked for again.
    await button(text.again).click();
    await expect(jobs(app)).toHaveCount(3);
    await button(text.cancel).click();
    await expect(jobsButton(app)).toHaveAccessibleName(text.over);
    await page.keyboard.press("Escape");
    await expect(page.locator(".jobs-panel")).toHaveCount(0);
    await expect(jobsButton(app)).toBeFocused();

    // The new video is in the queue, and the photo is still the one on screen.
    const state = await invoke(app, "get_state");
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
    const app = await launch("data", { settings: undefined });
    const { page } = app;
    await expect(jobsButton(app)).toHaveAccessibleName(text.waits);
    await app.capture(`disk-away-home-${locale}`);
    await jobsButton(app).click();
    await expect(page.locator(".job-state")).toHaveText(text.away);
    await expect(page.locator(".job-details")).toContainText(album);
    await app.capture(`disk-away-${locale}`);
    const retry = page.getByRole("button", { name: text.retry, exact: true });
    await retry.click();
    await expect(page.getByText(text.stillAway)).toBeVisible();
    await app.capture(`disk-still-away-${locale}`);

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
    await page.getByText(locale === "en" ? "Replace the original files" : "Reemplazar los archivos originales").click();
    const dialog = page.getByRole("alertdialog");
    for (const folder of folders) await expect(dialog).toContainText(join(folder, ".quick-media-organizer"));
    await app.capture(`batch-backups-${locale}`);
  });
}
