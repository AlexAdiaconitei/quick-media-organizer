import { mkdir, rename, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { expect } from "playwright/test";

import { makeFixtures } from "../scripts/make-fixtures.mjs";
import { invoke, registerFolders, test } from "./app.mjs";

const RULES = /Organize thousands of photos|Organiza miles de fotos/;

/**
 * Follows everything the page draws from its first moment: every change of the
 * document, and a picture of every frame. Works for the next load of the page.
 *
 * @param {any} app
 */
async function recordLoad(app) {
  await app.page.addInitScript(() => {
    /** @type {string[]} */
    const seen = [];
    Object.assign(window, { __seen: seen });
    const note = () => {
      const text = document.body?.innerText.trim();
      if (text !== undefined && text !== seen.at(-1)) seen.push(text);
      requestAnimationFrame(note);
    };
    new MutationObserver(() => {
      if (document.querySelector(".welcome-screen")) seen.push("rules in the document");
    }).observe(document, { childList: true, subtree: true });
    note();
  });
}

/**
 * Keeps the start from being answered while sessionStorage says "hold", or for
 * that many milliseconds. Only in the page: the backend stays as it is.
 *
 * @param {any} app @param {string} hold
 */
async function holdStart(app, hold) {
  await app.page.evaluate((value) => sessionStorage.setItem("hold", value), hold);
  await app.page.addInitScript(() => {
    const hold = sessionStorage.getItem("hold");
    if (!hold) return;
    const { webview } = /** @type {any} */ (window).chrome;
    const send = webview.postMessage.bind(webview);
    webview.postMessage = (/** @type {unknown} */ message) => {
      const asksToStart = typeof message === "string" && message.includes('"get_bootstrap"');
      if (!asksToStart) send(message);
      else if (hold !== "forever") setTimeout(() => send(message), Number(hold));
    };
  });
}

/** @param {any} app */
const drawn = (app) => app.page.evaluate(() => /** @type {any} */ (window).__seen);

// H1: `showWelcome` was born true and was corrected once the settings arrived.
// H2: nobody ticked "Don't show again", so `first_run_completed` is false.
for (const first_run_completed of [true, false]) {
  test(`with folders on the list the rules are never drawn (seen before: ${first_run_completed})`, async ({
    album,
    launch,
    workDir,
  }, testInfo) => {
    await registerFolders(join(workDir, "data"), [album]);
    // Connects as soon as the webview exists, before the app is ready.
    const app = await launch("data", { settings: { locale: "en", first_run_completed } });
    expect(app.firstFrames.join("\n")).not.toMatch(RULES);

    const session = await app.page.context().newCDPSession(app.page);
    /** @type {string[]} */
    const frames = [];
    session.on("Page.screencastFrame", ({ data, sessionId }) => {
      frames.push(data);
      void session.send("Page.screencastFrameAck", { sessionId });
    });
    await recordLoad(app);
    // Long enough for the splash to be on screen in several frames.
    await holdStart(app, "700");
    await session.send("Page.startScreencast", { format: "png", everyNthFrame: 1 });
    await app.page.reload();
    await app.page.locator(".app-shell").waitFor();
    await app.page.waitForTimeout(1000);
    await session.send("Page.stopScreencast");

    const states = await drawn(app);
    expect(states.join("\n")).not.toMatch(RULES);
    expect(states.join("\n")).not.toContain("rules in the document");
    // The recording works: it saw something before Home and then Home.
    expect(states.length).toBeGreaterThan(1);
    expect(states.at(-1)).toContain("album");
    await expect(app.page.locator(".workspace-list")).toBeVisible();
    await expect(app.page.locator("#splash")).toHaveCount(0);
    expect(frames.length).toBeGreaterThan(1);
    const dir = process.env.QMO_E2E_SCREENSHOTS ?? testInfo.outputDir;
    await mkdir(dir, { recursive: true });
    for (const [index, frame] of frames.entries()) {
      const name = `startup-${first_run_completed}-${String(index).padStart(2, "0")}.png`;
      await writeFile(join(dir, name), Buffer.from(frame, "base64"));
    }
  });
}

test("ten starts in a row end on Home, whatever happened to the last folder", async ({
  album,
  launch,
  workDir,
}) => {
  test.setTimeout(300_000);
  let app = await launch("data");
  await app.openFolder(album);
  await expect(app.page.locator("img.preview-media")).toBeVisible();
  await app.close();

  for (let start = 1; start <= 10; start += 1) {
    // H3: finished, moved away and back again.
    if (start === 4) {
      app = await launch("data", { settings: undefined });
      const [{ id }] = await invoke(app, "list_workspaces");
      await invoke(app, "open_workspace", { id });
      for (let file = 0; file < 5; file += 1) await invoke(app, "trash_current");
      await invoke(app, "close_workspace");
      await app.close();
    }
    if (start === 7) await rename(album, `${album}-moved`);
    app = await launch("data", { settings: undefined });
    const row = app.page.locator(".workspace-row");
    await expect(row, `start ${start}`).toHaveCount(1);
    await expect(app.page.locator("#splash")).toHaveCount(0);
    await expect(app.page.locator(".welcome-screen")).toHaveCount(0);
    await expect(app.page.locator("#rename-input")).toHaveCount(0);
    await expect(app.page.locator(".toast.error")).toHaveCount(0);
    expect((await invoke(app, "get_state")).folder_path ?? null).toBeNull();
    if (start === 5) await expect(row).toContainText("Finished");
    if (start === 8) await expect(row).toContainText("Not available");
    await app.close();
  }
});

for (const way of ["button", "Escape", "closing the app"]) {
  test(`the rules come out once: ${way}`, async ({ launch }) => {
    let app = await launch("data", { settings: { locale: "en" } });
    const rules = app.page.locator(".welcome-screen");
    await expect(rules).toBeVisible();
    await expect.poll(async () => (await app.settings()).first_run_completed).toBe(true);
    if (way === "button") await rules.getByRole("button", { name: "Got it" }).click();
    if (way === "Escape") await app.page.keyboard.press("Escape");
    if (way !== "closing the app") {
      await expect(rules).toHaveCount(0);
      await expect(app.page.getByRole("heading", { name: "No folders yet" })).toBeVisible();
    }
    await app.close();

    app = await launch("data", { settings: undefined });
    await expect(app.page.getByRole("heading", { name: "No folders yet" })).toBeVisible();
    await expect(app.page.locator(".welcome-screen")).toHaveCount(0);

    // They are still in Help.
    await app.page.keyboard.press("?");
    await expect(app.page.getByRole("dialog")).toContainText("Pick a folder full of phone media");
    await app.page.keyboard.press("Escape");
    await expect(app.page.getByRole("dialog")).toHaveCount(0);
  });
}

test("Escape closes Help and Options before the rules behind them", async ({ launch }) => {
  const { page } = await launch("data", { settings: { locale: "en" } });
  const rules = page.locator(".welcome-screen");
  for (const keys of ["?", "Control+o"]) {
    await page.keyboard.press(keys);
    await expect(page.getByRole("dialog")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await expect(rules).toBeVisible();
  }
});

for (const [locale, slow, retry, log] of [
  ["en", "taking longer than usual", "Try again", "View log"],
  ["es", "tardando más de lo normal", "Reintentar", "Ver registro"],
]) {
  test(`a start that does not answer offers to retry and to see the log (${locale})`, async ({
    launch,
  }) => {
    const app = await launch("data", { settings: { locale, first_run_completed: true } });
    const { page } = app;
    await expect(page.locator("#splash")).toHaveCount(0);
    await holdStart(app, "forever");
    await page.reload();
    const splash = page.locator("#splash");
    await expect(splash).toBeVisible();
    await expect(splash.getByRole("button")).toHaveCount(0);
    await app.capture(`splash-${locale}`);
    await expect(splash).toContainText(slow, { timeout: 12_000 });
    await expect(page.locator(".app-shell")).toHaveCount(0);
    await splash.getByRole("button", { name: log }).click();
    await expect(splash.locator("pre")).toContainText("error-log.jsonl");
    await app.capture(`splash-slow-${locale}`);

    await page.evaluate(() => sessionStorage.removeItem("hold"));
    await splash.getByRole("button", { name: retry }).click();
    await expect(splash).toHaveCount(0);
    await expect(page.locator(".home")).toBeVisible();
  });
}

test("without motion the splash says it with words", async ({ launch }) => {
  const app = await launch("data");
  const { page } = app;
  await holdStart(app, "700");
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.addInitScript(() => {
    const look = () => {
      const spinner = document.querySelector(".splash-spinner");
      const text = document.querySelector(".splash-text");
      if (!spinner || !text) return void requestAnimationFrame(look);
      Object.assign(window, {
        __splash: [getComputedStyle(spinner).display, text.getBoundingClientRect().width > 20],
      });
    };
    look();
  });
  await page.reload();
  await expect(page.locator(".home")).toBeVisible();
  expect(await page.evaluate(() => /** @type {any} */ (window).__splash)).toEqual(["none", true]);
});

/**
 * Loads the page again and holds back the answer about ffmpeg, which can
 * take long on a real computer.
 *
 * @param {import("playwright/test").Page} page
 */
async function startSlowly(page) {
  await page.addInitScript(() => {
    const view = /** @type {any} */ (window);
    const { webview } = view.chrome;
    const send = webview.postMessage;
    webview.postMessage = (/** @type {unknown} */ message) => {
      const request = typeof message === "string" ? JSON.parse(message) : null;
      if (request?.cmd === "check_ffmpeg") {
        const { callbacks } = view.__TAURI_INTERNALS__;
        const answer = callbacks.get(request.callback);
        callbacks.set(request.callback, (/** @type {unknown} */ found) => {
          view.finishStartup = () => answer(found);
        });
      }
      // The last thing that starting up does.
      if (request?.cmd === "set_ui_preferences") view.startupFinished = true;
      return send.call(webview, message);
    };
  });
  await page.reload();
  await page.waitForFunction(() => "finishStartup" in window);
}

/** @param {import("playwright/test").Page} page */
async function finishStartup(page) {
  await page.evaluate(() => /** @type {any} */ (window).finishStartup());
  await page.waitForFunction(() => "startupFinished" in window);
}

test("starting up does not take the focus from what is being used", async ({ album, launch }) => {
  const app = await launch("data");
  const { page } = app;
  await startSlowly(page);
  await app.openFolder(album);
  await expect(page.locator("img.preview-media")).toBeVisible();

  await page.keyboard.press("Control+f");
  await page.keyboard.type("tr");
  await finishStartup(page);
  await page.keyboard.type("ip");
  await expect(page.locator("#folder-picker-input")).toHaveValue("trip");
  await expect(page.locator("#rename-input")).toHaveValue("");
});

test("starting up leaves the focus where the user put it", async ({ album, launch }) => {
  const app = await launch("data");
  const { page } = app;
  await startSlowly(page);
  await app.openFolder(album);
  const options = page.getByRole("button", { name: "Options", exact: true });
  await expect(page.locator("img.preview-media")).toBeVisible();

  await options.focus();
  await finishStartup(page);
  await expect(options).toBeFocused();
});

test("a folder opened while starting up is not replaced by the last one", async ({
  album,
  workDir,
  launch,
}) => {
  const other = await makeFixtures({ out: join(workDir, "other"), images: 2, clips: false });
  const app = await launch("data");
  const { page } = app;
  await app.openFolder(album);
  await expect(page.locator(".app-shell")).toContainText("1 / 5");

  await startSlowly(page);
  await app.openFolder(other.album);
  await expect(page.locator(".app-shell")).toContainText("1 / 2");
  await finishStartup(page);
  await expect(page.locator(".app-shell")).toContainText("1 / 2");
});
