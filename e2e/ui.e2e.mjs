import { cp, mkdir, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { expect } from "playwright/test";

import { makeFixtures } from "../scripts/make-fixtures.mjs";
import { invoke, registerFolders, test } from "./app.mjs";
import { editFromHome, goTo, makeMatch, settled } from "./match.mjs";

/** @typedef {import("./app.mjs").App} App */
/** @typedef {"en" | "es"} Locale */

const LOCALES = /** @type {Locale[]} */ (["en", "es"]);
const settingsOf = (/** @type {Locale} */ locale) => ({ locale, first_run_completed: true });

/** Checks and pictures of what is on screen. @param {App} app @param {string} name @param {Locale} locale */
const look = (app, name, locale) => app.capture(`${name}-${locale}`, undefined, true);
const button = (/** @type {App} */ { page }, /** @type {string | RegExp} */ name) =>
  page.getByRole("button", { name, exact: true });
/** What has the focus, for the messages. @param {App} app */
const focused = (app) =>
  app.page.evaluate(() => {
    const element = /** @type {HTMLElement} */ (document.activeElement);
    return `${element.localName}.${element.className} ${element.getAttribute("aria-label") ?? element.innerText?.slice(0, 40)}`;
  });

/**
 * Goes round with Tab and says what gets no visible ring, or is not on screen.
 *
 * @param {App} app
 */
async function badStops(app) {
  const { page } = app;
  const bad = /** @type {string[]} */ ([]);
  await page.evaluate(() => Object.assign(window, { seen: new Set() }));
  for (let stop = 0; stop < 90; stop += 1) {
    await page.keyboard.press("Tab");
    const { problem, again } = await page.evaluate(() => {
      const element = /** @type {HTMLElement} */ (document.activeElement);
      const { seen } = /** @type {any} */ (window);
      if (element === document.body || seen.has(element)) return { problem: "", again: seen.has(element) };
      seen.add(element);
      const rings = (/** @type {Element} */ one) => {
        const { outlineStyle, outlineWidth, boxShadow } = getComputedStyle(one);
        return (outlineStyle !== "none" && parseFloat(outlineWidth) >= 2) || boxShadow !== "none";
      };
      const near = [element, ...element.querySelectorAll("*")];
      const inThumb = getComputedStyle(element, "::-webkit-slider-thumb").outlineStyle !== "none";
      const { left, top, width, height } = element.getBoundingClientRect();
      const onScreen = left + width > 0 && top + height > 0 && left < innerWidth && top < innerHeight;
      const what = `<${element.localName} class="${element.className}"> ${element.innerText?.slice(0, 30)}`;
      if (!onScreen) return { problem: `off screen: ${what}`, again: false };
      return { problem: near.some(rings) || inThumb ? "" : `no ring: ${what}`, again: false };
    });
    if (problem) bad.push(problem);
    if (again) break;
  }
  return bad;
}

/** Runs in the page: there is a new version, as far as the app knows. */
function offerUpdate() {
  const { chrome, __TAURI_INTERNALS__: tauri } = /** @type {any} */ (window);
  const send = chrome.webview.postMessage;
  const answers = /** @type {Record<string, object>} */ ({
    get_update_context: { current_version: "0.2.0", updater_configured: true },
    "plugin:updater|check": {
      rid: 1,
      currentVersion: "0.2.0",
      version: "0.3.0",
      body: "- A video editor\n- Jobs that go on by themselves",
      rawJson: {},
    },
  });
  chrome.webview.postMessage = (/** @type {any} */ message) => {
    const request = typeof message === "string" ? JSON.parse(message) : null;
    const answer = answers[request?.cmd];
    if (!answer) return send.call(chrome.webview, message);
    (tauri ?? /** @type {any} */ (window).__TAURI_INTERNALS__).runCallback(request.callback, answer);
  };
}

for (const locale of LOCALES) {
  const say = (/** @type {string} */ en, /** @type {string} */ es) => (locale === "en" ? en : es);

  test(`Home, the rules and the dialogs fit and can be used by everyone (${locale})`, async ({ album, workDir, launch }) => {
    const longName = join(workDir, "Fotos y vídeos del viaje de fin de curso a Portugal y Galicia, copia del móvil de casa");
    await cp(album, longName, { recursive: true });
    const first = await launch("rules", { settings: { locale, first_run_completed: false } });
    await look(first, "ui-rules", locale);
    await first.close();

    const empty = await launch("empty", { settings: settingsOf(locale) });
    await look(empty, "ui-home-empty", locale);
    await empty.close();

    const others = [1, 2, 3, 4, 5, 6].map((number) => join(workDir, `gone ${number}`));
    await registerFolders(join(workDir, "data"), [album, { path: longName, pinned: true }, ...others]);
    const app = await launch("data", { settings: settingsOf(locale) });
    const { page } = app;
    await expect(page.locator(".workspace-row")).toHaveCount(8);
    await expect(page.getByText(say("Not available", "No disponible")).first()).toBeVisible();
    await look(app, "ui-home", locale);
    expect(await badStops(app)).toEqual([]);
    await page.getByRole("searchbox").fill("zzz");
    await look(app, "ui-home-nothing", locale);
    await page.getByRole("searchbox").fill("");

    // Each dialog takes the focus, keeps it, and gives it back.
    const options = button(app, say("Options", "Opciones"));
    await options.focus();
    await page.keyboard.press("Enter");
    const dialog = page.getByRole("dialog");
    await expect(dialog).toBeVisible();
    await look(app, "ui-options", locale);
    for (let stop = 0; stop < 40; stop += 1) {
      await page.keyboard.press(stop % 8 === 7 ? "Shift+Tab" : "Tab");
      expect(await dialog.evaluate((box) => box.contains(document.activeElement)), await focused(app)).toBe(true);
    }
    await page.keyboard.press("Escape");
    await expect(dialog).toHaveCount(0);
    await expect(options).toBeFocused();
    await page.keyboard.press("?");
    await expect(dialog).toBeVisible();
    await look(app, "ui-help", locale);
    await page.keyboard.press("Escape");
    await expect(options).toBeFocused();

    await page.getByRole("button", { name: say("Actions for album", "Acciones de album") }).click();
    await expect(page.getByRole("menu")).toBeVisible();
    // A change of size closes it, sooner or later.
    await app.capture(`ui-home-menu-${locale}`, async () => {
      await page.keyboard.press("Escape");
      await expect(page.getByRole("menu")).toHaveCount(0);
      await page.getByRole("button", { name: say("Actions for album", "Acciones de album") }).click();
    }, true);
    await page.keyboard.press("Escape");
  });

  test(`the review fits and can be used by everyone (${locale})`, async ({ workDir, launch }) => {
    const { album } = await makeFixtures({ out: join(workDir, "media"), images: 2 });
    await mkdir(join(album, "trips"));
    await cp(join(album, "IMG_0001.jpg"), join(album, "trips", "x.jpg"));
    const app = await launch("data", { settings: settingsOf(locale) });
    const { page } = app;
    await app.openFolder(album);
    await expect(page.locator("img.preview-media")).toBeVisible();
    await look(app, "ui-review-photo", locale);
    expect(await badStops(app)).toEqual([]);

    // The bar can be folded, and is still folded the next time.
    const bar = button(app, say("Shortcuts", "Atajos"));
    await expect(bar).toHaveAttribute("aria-expanded", "true");
    await expect(page.locator(".kbd-chip")).toHaveCount(6);
    await bar.click();
    await expect(page.locator(".kbd-chip").first()).toBeHidden();
    await look(app, "ui-review-folded", locale);
    await expect.poll(async () => (await app.settings()).show_shortcuts).toBe(false);
    await bar.click();

    await page.keyboard.press("Control+f");
    await page.keyboard.type("tr");
    await look(app, "ui-folder-picker", locale);
    await page.keyboard.press("Enter");
    await expect(page.locator(".armed-banner")).toBeVisible();
    await look(app, "ui-review-armed", locale);
    await page.keyboard.press("Escape");
    await page.getByRole("tab", { name: say("Optimize", "Optimizar") }).click();
    await look(app, "ui-review-optimize", locale);
    await page.keyboard.press("ArrowLeft");
    await expect(page.getByRole("tab", { name: say("Rename", "Renombrar") })).toBeFocused();

    // A video: its own shortcuts, a trim, and undoing it takes the note away.
    await page.locator(".preview-stage").click();
    while (!(await page.locator(".preview-panel video").count())) {
      const seen = await page.locator("[data-media], .preview-media").first().getAttribute("src");
      await page.keyboard.press("Control+Space");
      await expect.poll(() => page.locator("[data-media], .preview-media").first().getAttribute("src")).not.toBe(seen);
    }
    await expect(page.locator(".video-trim-panel")).toBeVisible();
    await expect(page.locator(".kbd-chip").filter({ hasText: say("Video editor", "Editor de vídeo") })).toBeVisible();
    await look(app, "ui-review-video", locale);
    const video = page.locator(".preview-panel video");
    await video.evaluate((/** @type {HTMLVideoElement} */ one) => { one.pause(); one.currentTime = 11; });
    await expect.poll(() => video.evaluate((/** @type {HTMLVideoElement} */ one) => !one.seeking && one.currentTime)).toBeCloseTo(11, 1);
    await page.keyboard.press("Alt+[");
    await look(app, "ui-review-trim", locale);

    // Closing the options without a change leaves the video alone.
    await video.evaluate((one) => Object.assign(one, { isTheSame: true }));
    await page.keyboard.press("Control+o");
    await expect(page.getByRole("dialog")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await page.waitForTimeout(500);
    expect(await video.evaluate((one) => /** @type {any} */ (one).isTheSame)).toBe(true);

    await button(app, say("Apply trim only", "Solo recortar")).click();
    const applied = page.locator(".trim-applied");
    await expect(applied).toBeVisible({ timeout: 30_000 });
    await look(app, "ui-review-trimmed", locale);
    await page.keyboard.press("Control+z");
    await expect(applied).toHaveCount(0);

    // An error stays, and hides nothing.
    await page.evaluate(() => {
      const { chrome, __TAURI_INTERNALS__: tauri } = /** @type {any} */ (window);
      const send = chrome.webview.postMessage;
      chrome.webview.postMessage = (/** @type {any} */ message) => {
        const request = typeof message === "string" ? JSON.parse(message) : null;
        if (request?.cmd !== "undo_last") return send.call(chrome.webview, message);
        chrome.webview.postMessage = send;
        tauri.runCallback(request.error, "os error 1450");
      };
    });
    const error = page.locator(".toast.error");
    // Not heard while the one before is ending.
    await expect(async () => {
      await page.keyboard.press("Control+z");
      await expect(error).toContainText("os error 1450", { timeout: 500 });
    }).toPass();
    const [notice, field] = await Promise.all([error.boundingBox(), page.locator("#rename-input").boundingBox()]);
    expect(notice && field && notice.y >= field.y + field.height).toBe(true);
    await look(app, "ui-review-error", locale);
    await page.waitForTimeout(3000);
    await expect(error).toBeVisible();
    await error.locator(".toast-dismiss").click();
    await expect(error).toHaveCount(0);

    await page.keyboard.press("Control+o");
    await page.getByRole("button", { name: say("Layout: ", "Disposición: ") }).click();
    await page.getByRole("option", { name: say("Picture on top, controls below", "Imagen arriba, controles abajo") }).click();
    await page.keyboard.press("Escape");
    await look(app, "ui-review-bottom", locale);
    expect((await page.locator(".preview-panel").boundingBox())?.height).toBeGreaterThan(200);
    await page.emulateMedia({ reducedMotion: "reduce" });
    expect(await page.locator(".kbd-chip").first().evaluate((one) => parseFloat(getComputedStyle(one).transitionDuration))).toBeLessThan(0.001);
    await page.emulateMedia({ reducedMotion: null });

    for (let left = 8; left > 0 && !(await page.locator(".session-complete-card").count()); left -= 1) {
      await page.keyboard.press("Control+Space");
      await page.waitForTimeout(250);
    }
    await expect(page.locator(".session-complete-card")).toBeVisible();
    await look(app, "ui-review-end", locale);
  });

  test(`the header fits with everything there can be in it (${locale})`, async ({ album, launch }) => {
    const app = await launch("data", { settings: settingsOf(locale) });
    const { page } = app;
    await page.addInitScript(offerUpdate);
    await page.reload();
    await app.openFolder(album);
    await expect(page.locator("img.preview-media")).toBeVisible();
    await page.keyboard.press("Control+Space");
    await page.getByRole("tab", { name: say("Optimize", "Optimizar") }).click();
    await button(app, say("Optimize now", "Optimizar ahora")).click();
    await expect(page.locator(".jobs-button")).toBeVisible();
    await expect(button(app, say("Start over", "Empezar de nuevo"))).toBeVisible();
    const update = button(app, say("Update available", "Actualización disponible"));
    await expect(update).toBeVisible();
    await look(app, "ui-header", locale);
    await update.focus();
    await page.keyboard.press("Enter");
    await expect(page.getByRole("dialog")).toBeVisible();
    await look(app, "ui-update", locale);
    await page.keyboard.press("Escape");
    await expect(update).toBeFocused();
  });

  test(`the grid fits and can be used by everyone (${locale})`, async ({ workDir, launch }) => {
    const { album } = await makeFixtures({ out: join(workDir, "media"), images: 5 });
    await mkdir(join(album, "trips", "a folder with quite a long name for what fits in here"), { recursive: true });
    const app = await launch("data", { settings: settingsOf(locale) });
    const { page } = app;
    await app.openFolder(album);
    await expect(page.locator(".preview-stage")).toBeVisible();
    await page.keyboard.press("Alt+g");
    await expect(page.locator(".grid-view .media-grid")).toBeFocused();
    await look(app, "ui-grid", locale);
    expect(await badStops(app)).toEqual([]);

    // Its foot takes one row, even at the smallest size.
    await page.setViewportSize({ width: 900, height: 600 });
    await page.locator(".grid-view .media-grid").focus();
    await page.keyboard.press("Control+a");
    const foot = await page.locator(".grid-view footer").boundingBox();
    expect(foot?.height).toBeLessThan(60);
    await look(app, "ui-grid-selected", locale);
    await page.keyboard.press("F2");
    await expect(page.getByRole("dialog")).toBeVisible();
    await page.keyboard.type(say("beach", "playa"));
    await look(app, "ui-grid-rename", locale);
    await page.keyboard.press("Escape");
    await page.keyboard.press("Delete");
    await expect(page.getByRole("alertdialog")).toBeVisible();
    await look(app, "ui-grid-ask", locale);
    await page.keyboard.press("Escape");
    await page.getByRole("searchbox").fill("zzz");
    await look(app, "ui-grid-nothing", locale);
  });

  test(`the editor fits and can be used by everyone (${locale})`, async ({ workDir, launch }) => {
    const match = join(workDir, "match.mp4");
    await makeMatch(match, 60);
    const app = await launch("data", { settings: settingsOf(locale) });
    const { page } = app;
    await editFromHome(app, match);
    await settled(app);
    await look(app, "ui-editor-new", locale);
    const mark = async (/** @type {number} */ from, /** @type {number} */ to, /** @type {string} */ key) => {
      await goTo(app, `${from}`);
      await page.keyboard.press("i");
      await goTo(app, `${to}`);
      await page.keyboard.press("o");
      await page.keyboard.press(key);
    };
    await mark(5, 12, "Delete");
    await mark(33, 41, "Delete");
    await look(app, "ui-editor-parts", locale);
    expect(await badStops(app)).toEqual([]);
    await page.locator(".editor").focus();
    await page.keyboard.press("Control+e");
    await expect(page.getByRole("dialog")).toBeVisible();
    await look(app, "ui-editor-export", locale);
    await page.getByRole("radio", { name: /^(Exact|Exacto)/ }).check();
    await look(app, "ui-editor-exact", locale);
    await page.keyboard.press("Escape");
    await expect(page.locator(".editor")).toBeFocused();
    await page.getByRole("button", { name: /^(Take clips|Sacar clips)/ }).click();
    await look(app, "ui-editor-clips-none", locale);
    await mark(3, 9, "c");
    await mark(24, 30, "c");
    await look(app, "ui-editor-clips", locale);
    await page.keyboard.press("Control+e");
    await look(app, "ui-editor-clips-export", locale);
    await page.keyboard.press("Enter");
    // It is a job like any other, and its button is here too.
    await expect(page.locator(".jobs-button")).toHaveAccessibleName(say("Jobs: all done", "Trabajos: todo listo"), { timeout: 60_000 });
    await look(app, "ui-editor-exported", locale);
    await page.locator(".jobs-button").click();
    await look(app, "ui-editor-jobs", locale);
  });

  test(`the batch fits and can be used by everyone (${locale})`, async ({ workDir, launch }) => {
    const { album } = await makeFixtures({ out: join(workDir, "media"), images: 5 });
    await writeFile(join(album, "broken holiday video.mp4"), "this is not a video");
    const app = await launch("data", { settings: settingsOf(locale) });
    const { page } = app;
    const start = page.locator(".batch-view footer button").last();
    await page.keyboard.press("Control+b");
    await expect(page.locator(".batch-view")).toBeVisible();
    await look(app, "ui-batch-empty", locale);
    await expect(start).toBeDisabled();
    await page.keyboard.press("Escape");
    await expect(page.locator(".home")).toBeVisible();

    await app.openFolder(album);
    await expect(page.locator(".preview-stage")).toBeVisible();
    await page.keyboard.press("Control+b");
    await expect(page.locator(".batch-view .media-tile").first()).toBeVisible();
    await expect(start).toBeEnabled({ timeout: 60_000 });
    await look(app, "ui-batch", locale);
    expect(await badStops(app)).toEqual([]);
    await page.setViewportSize({ width: 900, height: 600 });
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(900);

    // One screen for files, settings and jobs.
    await page.getByText(say("Replace the original files", "Reemplazar los archivos originales")).click();
    await expect(page.getByRole("alertdialog")).toBeVisible();
    await look(app, "ui-batch-replace", locale);
    await page.keyboard.press("Escape");
    await expect(page.getByRole("alertdialog")).toHaveCount(0);
    await button(app, say("Only photos", "Solo fotos")).click();
    await look(app, "ui-batch-photos", locale);
    await button(app, say("Estimate output size", "Estimar tamaño de salida")).click();
    await expect(page.locator(".estimate")).toBeVisible({ timeout: 60_000 });
    await look(app, "ui-batch-estimate", locale);
    await button(app, say("All", "Todos")).click();
    await start.click();
    await expect(page.locator(".batch-view .job-item")).toHaveCount(1);
    await look(app, "ui-batch-working", locale);
    // It does not stop anything: another can be chosen, or the review go on.
    await expect(page.locator(".batch-view .media-tile").first()).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.locator("#rename-input")).toBeVisible();

    // It ends badly for one file: this is said until it is seen.
    const error = page.locator(".toast.error");
    await expect(error).toContainText(say("Open Jobs", "Abre Trabajos"), { timeout: 90_000 });
    await look(app, "ui-job-failed-notice", locale);
    await page.locator(".jobs-button").click();
    await expect(error).toHaveCount(0);
    await expect(page.locator(".jobs-panel .job-state")).toHaveClass(/failed/);
    await look(app, "ui-jobs-failed", locale);
    await page.getByRole("button", { name: /^(Try again with|Reintentar) / }).click();
    const names = async () =>
      (await invoke(app, "list_jobs")).at(-1).items.map((/** @type {any} */ item) => item.file_name);
    await expect.poll(names).toEqual(["broken holiday video.mp4"]);
    await expect(page.locator(".jobs-panel .job-item")).toHaveCount(1);
    await expect(page.locator(".jobs-panel .job-state")).toHaveClass(/failed/, { timeout: 60_000 });
    await page.keyboard.press("Escape");
    await expect(page.locator(".jobs-button")).toBeFocused();
  });
}
