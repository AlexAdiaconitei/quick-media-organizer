import { execFile } from "node:child_process";
import { mkdir, readdir, utimes } from "node:fs/promises";
import { join } from "node:path";
import { promisify } from "node:util";
import { expect } from "playwright/test";

import { test } from "./app.mjs";

const run = promisify(execFile);
const jpgs = async (/** @type {string} */ dir) =>
  (await readdir(dir).catch(() => [])).filter((name) => name.endsWith(".jpg"));

test("one armed folder takes a run of files until Esc", async ({ album, launch }) => {
  const app = await launch("data");
  const { page } = app;
  await app.openFolder(album);
  const name = page.locator("#rename-input");
  const banner = page.locator(".armed-banner");
  await expect(page.locator("img.preview-media")).toBeVisible();

  await page.keyboard.press("Control+f");
  await page.locator("#folder-picker-input").fill("trip");
  await page.keyboard.press("Enter");
  await expect(banner).toContainText("trip");

  for (const [index, title] of ["one", "two"].entries()) {
    await name.fill(title);
    await name.press("Enter");
    await expect.poll(() => jpgs(join(album, "trip"))).toHaveLength(index + 1);
    // The file moves before the app has saved it, and keys are ignored until then.
    const next = `IMG_000${index + 2}.jpg`;
    await expect(page.locator("img.preview-media")).toHaveAttribute("alt", next);
    await expect(banner).toContainText("trip");
  }
  expect((await jpgs(join(album, "trip"))).sort()).toEqual(["one.jpg", "two.jpg"]);

  await expect(name).toHaveValue("");
  await page.keyboard.press("ArrowRight");
  await expect(page.locator("img.preview-media")).toHaveAttribute("alt", "IMG_0004.jpg");
  await expect(banner).toContainText("trip");

  // Closing the picker, from its field or from a button, is not disarming.
  await page.keyboard.press("Control+f");
  await page.keyboard.press("Escape");
  await expect(page.locator(".folder-picker-card")).toHaveCount(0);
  await page.keyboard.press("Control+f");
  await page.locator(".folder-picker-card .ghost-btn").first().focus();
  await page.keyboard.press("Escape");
  await expect(page.locator(".folder-picker-card")).toHaveCount(0);
  await expect(banner).toContainText("trip");

  // A path typed and not confirmed is asked about once per Esc.
  await page.keyboard.press("Control+f");
  await page.locator("#folder-picker-input").fill("other");
  await page.keyboard.press("Escape");
  await expect(page.locator(".confirm-card")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.locator(".confirm-card")).toHaveCount(0);
  await expect(page.locator(".folder-picker-card")).toBeVisible();
  await page.keyboard.press("Escape");
  await page.keyboard.press("Enter");
  await expect(page.locator(".folder-picker-card")).toHaveCount(0);
  await expect(banner).toContainText("trip");

  await page.keyboard.press("Escape");
  await expect(banner).toHaveCount(0);
});

test("Delete removes the file only when no name is typed", async ({ album, launch }) => {
  const app = await launch("data");
  const { page } = app;
  await app.openFolder(album);
  const name = page.locator("#rename-input");
  await expect(page.locator("img.preview-media")).toBeVisible();

  await name.fill("ab");
  await name.press("Home");
  await name.press("Delete");
  await expect(name).toHaveValue("b");
  expect(await jpgs(join(album, "_deleted"))).toEqual([]);

  await name.fill("");
  await name.press("Delete");
  await expect.poll(() => jpgs(join(album, "_deleted"))).toEqual(["IMG_0001.jpg"]);
  await expect(page.locator("img.preview-media")).toHaveAttribute("alt", "IMG_0002.jpg");
});

test("quick arrows end on the file the next action applies to", async ({ album, launch }) => {
  const app = await launch("data");
  const { page } = app;
  await app.openFolder(album);
  const preview = page.locator("img.preview-media");
  await expect(preview).toHaveAttribute("alt", "IMG_0001.jpg");

  await page.evaluate(answerSkipsNewestFirst);
  // All in one task, faster than any hand. Only the last answer shows
  // IMG_0004, so seeing it means that no skip is left.
  await page.evaluate(() => {
    for (let press = 0; press < 3; press += 1) {
      document.activeElement?.dispatchEvent(
        new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true, cancelable: true }),
      );
    }
  });
  await expect(preview).toHaveAttribute("alt", "IMG_0004.jpg");
  await page.keyboard.press("Control+d");
  await expect.poll(() => jpgs(join(album, "_deleted"))).toEqual(["IMG_0004.jpg"]);
});

/**
 * Runs in the page. Skips that are waiting at the same time get their answers
 * in reverse, the worst order the backend could give. One alone is answered
 * straight away.
 */
function answerSkipsNewestFirst() {
  const { chrome, __TAURI_INTERNALS__: tauri } = /** @type {any} */ (window);
  const webview = chrome.webview;
  const send = webview.postMessage;
  /** @type {(() => void)[]} */
  let answers = [];
  let waiting = 0;
  webview.postMessage = (/** @type {unknown} */ message) => {
    const request = typeof message === "string" ? JSON.parse(message) : null;
    if (request?.cmd === "skip_current") {
      const answer = tauri.callbacks.get(request.callback);
      waiting += 1;
      tauri.callbacks.set(request.callback, (/** @type {unknown} */ state) => {
        answers.push(() => answer(state));
        if (answers.length < waiting) return;
        const ready = answers.reverse();
        answers = [];
        waiting = 0;
        for (const deliver of ready) deliver();
      });
    }
    return send.call(webview, message);
  };
}

test("the trim keys work from the video and from the name field", async ({ workDir, launch }) => {
  const album = join(workDir, "clips");
  await mkdir(album);
  const clip = join(album, "clip.mp4");
  await run(process.env.QMO_FFMPEG || "ffmpeg", [
    "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=30:duration=8",
    "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", clip,
  ]);
  await utimes(clip, new Date(2024, 0, 1), new Date(2024, 0, 1));

  const app = await launch("data");
  const { page } = app;
  await app.openFolder(album);
  const start = page.locator(".trim-handle-start");
  const end = page.locator(".trim-handle-end");
  await expect.poll(async () => Number(await end.inputValue())).toBeGreaterThan(7);

  const seek = (/** @type {number} */ seconds) =>
    page.locator("video").evaluate(async (element, time) => {
      const video = /** @type {HTMLVideoElement} */ (element);
      video.pause();
      const seeked = new Promise((done) => video.addEventListener("seeked", done, { once: true }));
      video.currentTime = time;
      await seeked;
    }, seconds);
  const value = async (/** @type {import("playwright/test").Locator} */ handle) =>
    Math.round(Number(await handle.inputValue()));

  await seek(2);
  await page.locator("video").focus();
  await page.keyboard.press("[");
  await expect.poll(() => value(start)).toBe(2);
  await seek(6);
  await page.locator("video").focus();
  await page.keyboard.press("]");
  await expect.poll(() => value(end)).toBe(6);

  const name = page.locator("#rename-input");
  await name.focus();
  await page.keyboard.press("[");
  await expect(name).toHaveValue("[");
  await seek(3);
  await name.focus();
  await page.keyboard.press("Alt+BracketLeft");
  await expect.poll(() => value(start)).toBe(3);
  await seek(5);
  await name.focus();
  await page.keyboard.press("Alt+BracketRight");
  await expect.poll(() => value(end)).toBe(5);
  await expect(name).toHaveValue("[");
});

