/** What is heard, and what is exported without sound. */
import { mkdir } from "node:fs/promises";
import { join } from "node:path";

import { expect } from "playwright/test";

import { test } from "./app.mjs";
import { editFromHome, hash, makeMatch, removeRange, run, settled } from "./match.mjs";

/** @param {string} file */
async function kinds(file) {
  const { stdout } = await run("ffprobe", ["-v", "error", "-show_entries", "stream=codec_type", "-of", "csv=p=0", file]);
  return stdout.trim().split(/\s+/);
}

/** @param {import("./app.mjs").App} app */
const player = (app) =>
  app.page.locator("video").evaluate((/** @type {HTMLVideoElement} */ video) => ({
    paused: video.paused,
    muted: video.muted,
    volume: video.volume,
    rate: video.playbackRate,
    time: Math.round(video.currentTime),
  }));

test("a video under review has the controls of the app", async ({ workDir, launch }) => {
  const folder = join(workDir, "one-video");
  await mkdir(folder);
  await makeMatch(join(folder, "match.mp4"), 60);
  const app = await launch("data");
  const { page } = app;
  await app.openFolder(folder);
  await settled(app);
  const video = page.locator("video");
  await expect(video).not.toHaveAttribute("controls");

  await page.getByRole("button", { name: "Pause", exact: true }).click();
  await expect.poll(async () => (await player(app)).paused).toBe(true);
  // The pointer leaves the focus on the video, whose keys work right away.
  await expect(video).toBeFocused();
  await page.keyboard.press("Home");
  await page.keyboard.press("ArrowRight");
  await expect.poll(async () => (await player(app)).time).toBe(10);
  await page.getByRole("button", { name: "Forward 10 seconds" }).click();
  await expect.poll(async () => (await player(app)).time).toBe(20);
  await page.getByRole("button", { name: "Back 10 seconds" }).click();
  await expect.poll(async () => (await player(app)).time).toBe(10);
  await expect(page.getByRole("slider", { name: "Position in the video" })).toHaveAttribute("aria-valuetext", "0:10");

  expect((await player(app)).muted).toBe(true);
  await page.keyboard.press("m");
  await expect.poll(async () => (await player(app)).muted).toBe(false);
  const volume = page.getByRole("slider", { name: "Volume" });
  await volume.focus();
  await page.keyboard.press("ArrowLeft");
  await expect.poll(async () => (await player(app)).volume).toBeCloseTo(0.95);
  expect((await player(app)).time).toBe(10);
  await page.getByRole("button", { name: "Speed: 1×" }).click();
  await expect.poll(async () => (await player(app)).rate).toBe(1.5);
  await app.capture("player-en");

  await page.keyboard.press("f");
  await expect(page.getByRole("button", { name: "Exit full screen" })).toBeVisible();
  // Nothing happens to a file whose name is not in sight.
  await page.keyboard.press("Delete");
  await page.keyboard.press("e");
  await page.waitForTimeout(300);
  await expect(video).toBeVisible();
  await app.capture("player-full-en");
  await page.keyboard.press("f");
  await expect(page.getByRole("button", { name: "Full screen", exact: true })).toBeVisible();
  await video.click();
  await expect.poll(async () => (await player(app)).paused).toBe(false);
});

test("the editor is muted from its tools, and exports without sound", async ({ workDir, launch }) => {
  const folder = join(workDir, "one-video");
  await mkdir(folder);
  const source = join(folder, "match.mp4");
  await makeMatch(source, 30);
  const original = await hash(source);
  const app = await launch("data", { settings: { locale: "es", first_run_completed: true } });
  const { page } = app;
  await editFromHome(app, source);
  await settled(app);

  await page.getByRole("button", { name: "Activar el sonido" }).click();
  await expect.poll(async () => (await player(app)).muted).toBe(false);
  await page.keyboard.press("m");
  await expect.poll(async () => (await player(app)).muted).toBe(true);

  await page.getByRole("button", { name: "Adelantar 10 segundos" }).click();
  await expect.poll(async () => (await player(app)).time).toBe(10);
  await page.getByRole("button", { name: "Atrasar 10 segundos" }).click();
  await expect.poll(async () => (await player(app)).time).toBe(0);

  // Whole, there is only something to export if the sound goes.
  await page.keyboard.press("Control+e");
  const dialog = page.getByRole("dialog");
  const start = dialog.getByRole("button", { name: "Exportar", exact: true });
  await expect(start).toBeDisabled();
  await dialog.getByLabel("Sin sonido").check();
  await expect(dialog.getByText(/No has quitado ninguna parte/)).toBeVisible();
  await app.capture("export-silent-es");
  await dialog.getByLabel("Nombre del archivo").fill("entero");
  await start.click();
  await expect(page.getByText("Exportado como «entero.mp4»")).toBeVisible({ timeout: 60_000 });
  expect(await kinds(join(folder, "entero.mp4"))).toEqual(["video"]);

  await removeRange(app, "0", "12");
  await page.keyboard.press("Control+e");
  await dialog.getByLabel("Nombre del archivo").fill("parte");
  await expect(dialog.getByLabel("Sin sonido")).toBeChecked();
  await start.click();
  await expect(page.getByText("Exportado como «parte.mp4»")).toBeVisible({ timeout: 60_000 });
  expect(await kinds(join(folder, "parte.mp4"))).toEqual(["video"]);
  expect(await hash(source)).toBe(original);
  await app.capture("editor-sound-es");
});
