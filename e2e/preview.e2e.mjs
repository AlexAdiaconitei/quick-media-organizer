import { execFile } from "node:child_process";
import { mkdir, readdir, rename } from "node:fs/promises";
import { join } from "node:path";
import { promisify } from "node:util";
import { expect } from "playwright/test";

import { test } from "./app.mjs";

const run = promisify(execFile);

/**
 * The webview only decodes HEVC through the system. Without it, it answers the
 * same as in a computer that lacks the extension.
 */
const WITHOUT_HEVC = "--disable-accelerated-video-decode";

const HEVC = ["-c:v", "libx265", "-preset", "ultrafast", "-tag:v", "hvc1", "-x265-params", "log-level=error"];
const H264 = ["-c:v", "libx264", "-preset", "ultrafast"];

/** @param {string} file @param {number} seconds @param {string[]} codec */
async function clip(file, seconds, codec, size = "960x540") {
  await run("ffmpeg", [
    "-v", "error", "-f", "lavfi", "-i", `testsrc2=size=${size}:rate=30:duration=${seconds}`,
    "-f", "lavfi", "-i", `sine=frequency=440:beep_factor=4:duration=${seconds}`,
    ...codec, "-pix_fmt", "yuv420p", "-c:a", "aac", file,
  ]);
}

/** @param {import("playwright/test").Page} page @param {string} name */
async function picture(page, name) {
  if (!process.env.QMO_SHOTS) return;
  await mkdir(process.env.QMO_SHOTS, { recursive: true });
  for (const [width, height] of [[900, 600], [1320, 900]]) {
    await page.setViewportSize({ width, height });
    await page.screenshot({ path: join(process.env.QMO_SHOTS, `${name}-${width}.png`) });
  }
}

/** @param {import("playwright/test").Page} page */
const watching = (page) =>
  page.evaluate(() => {
    const video = document.querySelector("video");
    return video && {
      source: video.currentSrc.startsWith("blob:") ? "light" : decodeURIComponent(video.currentSrc),
      width: video.videoWidth,
      height: video.videoHeight,
      time: video.currentTime,
      duration: video.duration,
      frames: video.getVideoPlaybackQuality().totalVideoFrames,
      error: video.error?.message,
    };
  });

/** @param {import("playwright/test").Page} page @param {number} time */
const seek = (page, time) =>
  page.evaluate(
    (time) =>
      new Promise((resolve) => {
        const video = /** @type {HTMLVideoElement} */ (document.querySelector("video"));
        video.pause();
        video.addEventListener("seeked", () => resolve(video.currentTime), { once: true });
        video.currentTime = time;
      }),
    time,
  );

for (const locale of ["en", "es"]) {
  test(`plays HEVC without the extension while its light version is made (${locale})`, async ({ workDir, launch }) => {
    const album = join(workDir, "album");
    await mkdir(album);
    await clip(join(album, "match.mp4"), 160, HEVC);

    const app = await launch("data", {
      settings: { locale, first_run_completed: true },
      browserArguments: WITHOUT_HEVC,
    });
    const { page } = app;
    expect(
      await page.evaluate(() =>
        document.createElement("video").canPlayType('video/mp4; codecs="hvc1.1.6.L120.90"'),
      ),
      "this webview still decodes HEVC",
    ).toBe("");

    await app.openFolder(album);
    await expect.poll(() => watching(page).then((video) => video?.frames ?? 0)).toBeGreaterThan(10);
    const video = await watching(page);
    expect(video).toMatchObject({ source: "light", width: 960, height: 540 });
    expect(video?.duration).toBeCloseTo(160, 0);
    // It did not wait for the whole version.
    const hint = page.locator(".video-preview-hint");
    await expect(hint).toContainText(/\d+ ?%/);
    await picture(page, `light-making-${locale}`);

    // Marks set meanwhile stay, and so does the position.
    await seek(page, 12);
    await page.locator(".trim-actions .ghost-btn").first().click();
    expect(await page.locator(".trim-handle-start").inputValue().then(Number)).toBeCloseTo(12, 0);

    // Where nothing has been made yet.
    expect(await seek(page, 130)).toBeCloseTo(130, 1);

    await expect(hint).toHaveText(/^(Light version \(540p\)\. The|Versión ligera \(540p\)\. El)/, { timeout: 60_000 });
    expect(await page.locator(".trim-handle-start").inputValue().then(Number)).toBeCloseTo(12, 0);
    for (const time of [15, 100.5, 159, 60]) expect(await seek(page, time)).toBeCloseTo(time, 1);
    await page.evaluate(() => document.querySelector("video")?.play());
    await expect.poll(() => watching(page).then((video) => video?.time ?? 0)).toBeGreaterThan(61);
    await picture(page, `light-done-${locale}`);
  });
}

test("a video is renamed while its light version is made", async ({ workDir, launch }) => {
  const album = join(workDir, "album");
  await mkdir(album);
  await clip(join(album, "a.mp4"), 100, HEVC);
  await clip(join(album, "b.mp4"), 2, H264);
  const app = await launch("data", { browserArguments: WITHOUT_HEVC });
  await app.openFolder(album);
  await expect(app.page.locator(".video-preview-hint")).toContainText("%");
  await app.page.locator("#rename-input").fill("Match");
  await app.page.locator("#rename-input").press("Enter");
  await expect.poll(() => readdir(album)).toEqual(expect.arrayContaining(["Match.mp4", "b.mp4"]));
  await expect.poll(() => watching(app.page).then((video) => video?.source)).toContain("b.mp4");
});

test("an MKV plays as it is, and a camera stream in another container", async ({ workDir, launch }) => {
  const album = join(workDir, "album");
  await mkdir(album);
  await clip(join(album, "a.mkv"), 5, H264);
  await clip(join(album, "b.mts"), 5, [...H264, "-f", "mpegts"]);
  const app = await launch("data");
  await app.openFolder(album);
  await expect.poll(() => watching(app.page).then((video) => video?.frames ?? 0)).toBeGreaterThan(5);
  expect((await watching(app.page))?.source).toContain("a.mkv");
  await app.page.keyboard.press("ArrowRight");
  await expect.poll(() => watching(app.page).then((video) => video?.source ?? "")).toContain("previews");
  await expect.poll(() => watching(app.page).then((video) => video?.frames ?? 0)).toBeGreaterThan(5);
});

test("what cannot be played says why, and a cancelled copy goes on", async ({ workDir, launch }) => {
  const album = join(workDir, "album");
  await mkdir(album);
  await clip(join(album, "b.mp4"), 160, HEVC);
  await rename(join(album, "b.mp4"), join(album, "a.mp4"));
  await run("ffmpeg", ["-v", "error", "-f", "lavfi", "-i", "sine=duration=1", join(album, "z.wav")]);
  await rename(join(album, "z.wav"), join(album, "z.mp4"));
  for (const locale of ["en", "es"]) {
    const app = await launch(`data-${locale}`, {
      settings: { locale, first_run_completed: true },
      browserArguments: WITHOUT_HEVC,
    });
    const { page } = app;
    await app.openFolder(album);
    const hint = page.locator(".video-preview-hint");
    await expect(hint).toContainText("%");
    await hint.getByRole("button").click();
    await expect(hint).toContainText(/stopped|detenida/);
    await picture(page, `light-stopped-${locale}`);
    await hint.getByRole("button").click();
    await expect(hint).toContainText(/ready|lista|unchanged|no cambia/);

    await page.keyboard.press("ArrowRight");
    await expect(page.getByText(/cannot be played here|no se puede reproducir aquí/)).toBeVisible();
    await picture(page, `unreadable-${locale}`);

    await page.getByRole("button", { name: /^(Options|Opciones)$/ }).click();
    await page.getByRole("button", { name: /Space for video previews|Espacio para vistas previas/ }).click();
    await picture(page, `options-${locale}`);
    await page.getByRole("option", { name: "20 GB" }).click();
    await expect.poll(() => app.settings().then((settings) => settings.preview_cache_gb)).toBe(20);
    await app.close();
  }
});

test("the pictures and the sound for the timeline can be shown", async ({ workDir, launch }) => {
  const album = join(workDir, "album");
  await mkdir(album);
  await clip(join(album, "a.mp4"), 40, H264);
  const app = await launch("data");
  const { page } = app;
  await app.openFolder(album);
  await expect.poll(() => watching(page).then((video) => video?.frames ?? 0)).toBeGreaterThan(5);
  const result = await page.evaluate(async (path) => {
    // @ts-expect-error -- injected by Tauri
    const { invoke, convertFileSrc } = window.__TAURI_INTERNALS__;
    const id = crypto.randomUUID();
    await invoke("resolve_video_preview", { id, path, hevc: true });
    let frames = [];
    do {
      await new Promise((resolve) => setTimeout(resolve, 100));
      frames = await invoke("request_filmstrip", { id });
    } while (frames.some((/** @type {any} */ frame) => !frame.file));
    const image = new Image();
    image.src = convertFileSrc(frames[20].file);
    await image.decode();
    const sound = await invoke("get_waveform", { id });
    await invoke("close_video_preview", { id });
    return { frames: frames.length, height: image.naturalHeight, loudest: Math.max(...sound.peaks) };
  }, join(album, "a.mp4"));
  expect(result).toMatchObject({ frames: 40, height: 96 });
  expect(result.loudest).toBeGreaterThan(10);
});
