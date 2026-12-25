import { join } from "node:path";
import { expect } from "playwright/test";

import { makeFixtures } from "../scripts/make-fixtures.mjs";
import { test } from "./app.mjs";

/**
 * Loads the page again and holds back the answer about ffmpeg, which starting
 * up waits for and can take long on a real computer.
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
