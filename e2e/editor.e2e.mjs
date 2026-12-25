import { execFile, execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { once } from "node:events";
import { createReadStream } from "node:fs";
import { copyFile, mkdir, readdir, readFile, rm, stat, utimes, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { promisify } from "node:util";
import { expect } from "playwright/test";

import { invoke, test } from "./app.mjs";

const run = promisify(execFile);
const KEYFRAME_SECONDS = 10;

/** @param {string} file */
async function hash(file) {
  const sum = createHash("sha256");
  const stream = createReadStream(file).on("data", (chunk) => sum.update(chunk));
  await once(stream, "end");
  return sum.digest("hex");
}

/**
 * Shows its own running time. Each second starts with a white square and a
 * beep, so that picture and sound can be compared anywhere.
 *
 * @param {string} file @param {number} seconds
 */
async function makeMatch(file, seconds) {
  const square = "drawbox=x=280:y=140:w=80:h=80:t=fill";
  const gop = `${30 * KEYFRAME_SECONDS}`;
  await run("ffmpeg", [
    "-v", "error", "-f", "lavfi", "-i",
    `testsrc2=size=640x360:rate=30:duration=${seconds},${square}:color=black,${square}:color=white:enable='lt(mod(t,1),0.1)'`,
    "-f", "lavfi", "-i", `sine=frequency=440:beep_factor=4:sample_rate=48000:duration=${seconds}`,
    "-c:v", "libx264", "-preset", "ultrafast", "-crf", "32", "-pix_fmt", "yuv420p", "-bf", "2",
    "-g", gop, "-keyint_min", gop, "-sc_threshold", "0", "-c:a", "aac", "-b:a", "96k", file,
  ]);
}

/** Two hours, from twenty minutes. @param {string} folder */
async function makeLongMatch(folder) {
  const [part, match] = [join(folder, "part.mp4"), join(folder, "match.mp4")];
  await makeMatch(part, 1200);
  await run("ffmpeg", ["-v", "error", "-stream_loop", "5", "-i", part, "-c", "copy", match]);
  await rm(part);
  return match;
}

/** @param {string} file */
async function durations(file) {
  const { stdout } = await run("ffprobe", [
    "-v", "error", "-show_entries", "format=duration:stream=codec_type,duration", "-of", "json", file,
  ]);
  const { format, streams } = JSON.parse(stdout);
  const of = (/** @type {string} */ kind) =>
    Number(streams.find((/** @type {any} */ stream) => stream.codec_type === kind).duration);
  return { whole: Number(format.duration), video: of("video"), audio: of("audio") };
}

/**
 * Seconds from each white square to its beep, around one point.
 *
 * @param {string} file @param {number} at
 */
async function soundDelays(file, at) {
  const { stderr } = await run("ffmpeg", [
    "-hide_banner", "-nostats", "-ss", `${at}`, "-t", "6", "-i", file,
    "-vf", "crop=40:40:300:160,signalstats,metadata=print:key=lavfi.signalstats.YAVG",
    "-af", "bandpass=f=1760:w=200,silencedetect=n=-30dB:d=0.3", "-f", "null", "-",
  ], { maxBuffer: 1e8 });
  const beeps = [...stderr.matchAll(/silence_end: ([\d.]+)/g)].map(([, time]) => Number(time));
  const frames = [...stderr.matchAll(/pts_time:([\d.]+)[\s\S]*?YAVG=(\d+)/g)];
  const squares = frames
    .filter(([, , level], index) => index > 0 && Number(level) > 128 && Number(frames[index - 1][2]) < 128)
    .map(([, time]) => Number(time));
  expect(squares.length).toBeGreaterThan(3);
  // A beep is found by the silence before it, so those at either edge are not.
  return squares.filter((square) => square > 0.5 && square < 5).map((square) =>
    beeps.map((beep) => beep - square).reduce((a, b) => (Math.abs(a) < Math.abs(b) ? a : b)),
  );
}

/** @param {import("./app.mjs").App} app @param {string} video */
async function editFromHome(app, video) {
  await app.answerVideoDialog(video);
  await app.page.getByRole("button", { name: /^(Edit a video|Editar un vídeo)…$/ }).click();
  await expect(app.page.locator(".timeline")).toBeVisible();
}

/** @param {import("./app.mjs").App} app @param {string} time */
async function goTo(app, time) {
  await app.page.getByRole("textbox", { name: /^(Current time|Tiempo actual)$/ }).fill(time);
  await app.page.keyboard.press("Enter");
}

/** @param {import("./app.mjs").App} app @param {string} from @param {string} to */
async function removeRange(app, from, to) {
  await goTo(app, from);
  await app.page.keyboard.press("i");
  await goTo(app, to);
  await app.page.keyboard.press("o");
  await app.page.keyboard.press("Delete");
}

/** Start, end and length of each part, as shown. @param {import("./app.mjs").App} app */
const parts = (app) =>
  app.page.locator("li.part").evaluateAll((rows) =>
    rows.map((row) => [...row.querySelectorAll("input")].map((input) => input.value)),
  );

/** @param {string} clock */
const seconds = (clock) => clock.split(":").reduce((sum, part) => sum * 60 + Number(part), 0);

/** The answer comes when every pixel of the video is there. @param {import("./app.mjs").App} app */
const settled = (app) =>
  app.page.waitForFunction(() => {
    const video = document.querySelector("video");
    return !!video && video.readyState >= 2 && !video.seeking;
  });

test("removes three parts of a two hour match and exports the rest", async ({ workDir, launch }) => {
  test.setTimeout(240_000);
  const folder = join(workDir, "one-match");
  await mkdir(folder);
  const match = await makeLongMatch(folder);
  const [original, before] = await Promise.all([hash(match), stat(match)]);

  const app = await launch("data");
  const { page } = app;
  await editFromHome(app, match);
  await settled(app);
  await app.capture("editor-new-en");

  const started = Date.now();
  await removeRange(app, "0", "10:03");
  await removeRange(app, "55:00", "1:10:03");
  await goTo(app, "1:52:00");
  await page.keyboard.press("i");
  await page.keyboard.press("End");
  await page.keyboard.press("Delete");
  const cutIn = Date.now() - started;
  // On the closest frame to each time.
  const shown = (await parts(app)).map((times) => times.map(seconds));
  const asked = [[603, 3300, 2697], [4203, 6720, 2517]];
  expect(shown).toHaveLength(2);
  for (const [index, times] of asked.entries()) {
    for (const [field, time] of times.entries()) {
      expect(Math.abs(shown[index][field] - time)).toBeLessThan(0.04);
    }
  }
  await expect(page.getByText(/^Starts (2\.9|3\.0) s earlier$/)).toHaveCount(2);
  await expect(page.locator("strong.final")).toHaveText(/^1:(27:00|26:59)$/);
  await expect(page.getByText("Cuts saved")).toBeVisible();
  await expect.poll(() => page.locator(".track img, .track canvas").count()).toBeGreaterThan(0);
  await app.capture("editor-cut-en");

  await page.getByRole("button", { name: "Export…" }).click();
  await app.capture("export-en");
  await page.getByLabel("File name").fill("Final match");
  const exporting = Date.now();
  await page.keyboard.press("Enter");
  await expect(page.getByText("Exported as “Final match.mp4”")).toBeVisible({ timeout: 90_000 });
  console.log(`three parts removed in ${cutIn} ms, exported in ${Date.now() - exporting} ms`);
  await app.capture("exported-en");

  expect(await readdir(folder)).toEqual(["Final match.mp4", "match.mp4"]);
  expect(await hash(match)).toBe(original);
  expect((await stat(match)).mtimeMs).toBe(before.mtimeMs);

  const result = join(folder, "Final match.mp4");
  const { whole, video, audio } = await durations(result);
  expect(Math.abs(whole - 87 * 60)).toBeLessThan(0.5);
  expect(Math.abs(video - audio)).toBeLessThan(0.1);

  // Exporting elsewhere does not use the cuts up.
  await page.keyboard.press("Escape");
  await utimes(match, new Date(), new Date());
  await editFromHome(app, match);
  await expect(page.getByText(/This video has changed since you cut it/)).toBeVisible();
  expect(await parts(app)).toHaveLength(2);
  await app.capture("changed-en");
  // Around the start, the join and the end, compared with the original.
  const [reference] = await soundDelays(match, 3000.2);
  const join1 = 45 * 60;
  for (const at of [0.2, join1 - 7.8, join1 + 0.2, whole - 8]) {
    for (const delay of await soundDelays(result, at)) {
      expect(Math.abs(delay - reference), `at ${at}`).toBeLessThan(0.05);
    }
  }
});

test("finds the cuts again after the app dies half way, and says when the video changed", async ({ workDir, launch }) => {
  const folder = join(workDir, "one-video");
  await mkdir(folder);
  const video = join(folder, "match.mp4");
  await makeMatch(video, 60);

  const killed = await launch("data");
  await editFromHome(killed, video);
  await removeRange(killed, "0", "12");
  await removeRange(killed, "30", "41");
  await expect(killed.page.getByText("Cuts saved")).toBeVisible();
  // Half marked: that is all that can be lost.
  await goTo(killed, "50");
  await killed.page.keyboard.press("i");
  const cut = await parts(killed);
  expect(cut).toHaveLength(2);
  killed.child.kill("SIGKILL");
  await killed.close();
  expect(await readdir(folder)).toEqual(["match.mp4"]);

  const app = await launch("data", { settings: { locale: "es", first_run_completed: true } });
  const { page } = app;
  await app.capture("home-empty-es");
  await editFromHome(app, video);
  await expect(page.getByText("Aquí están tus cortes de la última vez.")).toBeVisible();
  expect(await parts(app)).toEqual(cut);
  await settled(app);
  await app.capture("recovered-es");

  // What was removed comes back with one click, and the click can be undone.
  await page.getByRole("button", { name: "Recuperar de 0:00:30 a 0:00:41" }).last().click();
  expect(await parts(app)).toHaveLength(1);
  await page.keyboard.press("Control+z");
  expect(await parts(app)).toEqual(cut);
  await page.getByLabel("Duración de la parte 1").fill("5");
  await page.keyboard.press("Enter");
  expect((await parts(app))[0]).toEqual(["0:00:12.000", "0:00:17.000", "0:00:05.000"]);
  await expect(page.getByText("Cortes guardados")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.locator(".home")).toBeVisible();

  await makeMatch(join(workDir, "other.mp4"), 50);
  await copyFile(join(workDir, "other.mp4"), video);
  await editFromHome(app, video);
  await expect(page.getByText(/Este vídeo ha cambiado desde que lo cortaste/)).toBeVisible();
  await app.capture("changed-es");
  // Leaving without an answer asks again.
  await page.keyboard.press("Escape");
  await editFromHome(app, video);
  await page.getByRole("button", { name: "Conservarlos" }).click();
  await expect(page.getByText(/Este vídeo ha cambiado/)).toBeHidden();
  await page.keyboard.press("Escape");
  await editFromHome(app, video);
  await expect(page.getByText("Aquí están tus cortes de la última vez.")).toBeVisible();
  await page.getByRole("button", { name: "Empezar de cero" }).click();
  expect(await parts(app)).toHaveLength(1);
});

test("plays the result without showing what was removed", async ({ workDir, launch }) => {
  const video = join(workDir, "match.mp4");
  await makeMatch(video, 60);
  const app = await launch("data");
  const { page } = app;
  await editFromHome(app, video);
  await settled(app);
  const removed = [[4, 13], [16, 34.5], [37, 52]];
  for (const [from, to] of removed) await removeRange(app, `${from}`, `${to}`);
  await goTo(app, "2");
  await settled(app);

  await page.evaluate(() => {
    const element = /** @type {HTMLVideoElement} */ (document.querySelector("video"));
    const shown = /** @type {{ at: number, media: number }[]} */ ([]);
    Object.assign(window, { shown });
    const follow = (/** @type {number} */ now, /** @type {VideoFrameCallbackMetadata} */ frame) => {
      shown.push({ at: frame.expectedDisplayTime ?? now, media: frame.mediaTime });
      element.requestVideoFrameCallback(follow);
    };
    element.requestVideoFrameCallback(follow);
  });
  await page.keyboard.press("p");
  await expect(page.getByText("Playing the result")).toBeVisible();
  await app.capture("result-en");
  await expect(page.getByText("Playing the result")).toBeHidden({ timeout: 60_000 });

  const shown = await page.evaluate(() => /** @type {any} */ (window).shown);
  const isRemoved = (/** @type {number} */ time) =>
    removed.some(([from, to]) => time >= from - 0.001 && time < to - 0.034);
  let longest = 0;
  let current = 0;
  for (const [index, { at, media }] of shown.entries()) {
    const until = shown[index + 1]?.at ?? at;
    current = isRemoved(media) ? current + until - at : 0;
    longest = Math.max(longest, current);
  }
  const visited = [3, 15, 36, 58].map((time) =>
    shown.some((/** @type {any} */ frame) => Math.abs(frame.media - time) < 0.5),
  );
  console.log(`${shown.length} frames; removed ones on screen for ${longest.toFixed(0)} ms at most`);
  expect(visited).toEqual([true, true, true, true]);
  expect(longest).toBeLessThan(150);
});

test("offers the exact cut in place, and replaces the original only when told twice", async ({ workDir, launch }) => {
  const folder = join(workDir, "one-video");
  await mkdir(folder);
  const video = join(folder, "match.mp4");
  await makeMatch(video, 30);
  const original = await hash(video);

  const app = await launch("data", { settings: { locale: "es", first_run_completed: true } });
  const { page } = app;
  await app.openFolder(folder);
  await expect(page.locator("video")).toBeVisible();
  await page.keyboard.press("Alt+e");
  await expect(page.locator(".timeline")).toBeVisible();
  await settled(app);
  // The only keyframe before it is the first one: nothing could be removed.
  await removeRange(app, "0", "6");
  await expect(page.getByText("Empieza 6,0 s antes")).toBeVisible();
  await page.keyboard.press("Control+e");
  await page.keyboard.press("Enter");
  await expect(page.getByText(/no se puede cortar ahí sin recodificar/)).toBeVisible();
  await app.capture("refused-es");
  await page.getByRole("button", { name: "Exportar con corte exacto" }).click();
  await expect(page.getByText("Exportado como «match_cut.mp4»")).toBeVisible({ timeout: 60_000 });
  expect(Math.abs((await durations(join(folder, "match_cut.mp4"))).video - 24)).toBeLessThan(0.1);
  expect(await hash(video)).toBe(original);

  await page.keyboard.press("Control+e");
  await page.getByLabel("Comprimirlo también").check();
  await page.getByLabel("Reemplazar el original").check();
  await expect(page.getByRole("dialog").getByText(/unos .*[KM]B$/)).toBeVisible({ timeout: 30_000 });
  await app.capture("export-replace-es");
  await page.getByRole("button", { name: "Exportar y reemplazar…" }).click();
  await expect(page.getByRole("alertdialog")).toContainText("¿Reemplazar «match.mp4»");
  await app.capture("replace-ask-es");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("alertdialog")).toBeHidden();
  await expect(page.getByRole("dialog")).toBeVisible();
  expect(await hash(video)).toBe(original);

  await page.getByRole("button", { name: "Exportar y reemplazar…" }).click();
  await page.getByRole("button", { name: "Reemplazar", exact: true }).click();
  await expect(page.getByText(/Este es ya el vídeo editado/)).toBeVisible({ timeout: 60_000 });
  expect(await parts(app)).toHaveLength(1);
  await settled(app);
  await app.capture("replaced-es");
  expect(await hash(video)).not.toBe(original);
  await page.keyboard.press("Escape");
  await expect(page.locator(".workspace")).toBeVisible();
  await page.keyboard.press("Control+z");
  await expect.poll(() => hash(video).catch(() => "")).toBe(original);

  // The original is back, and so is what was cut from it.
  await expect(page.locator("video")).toBeVisible();
  await page.keyboard.press("Alt+e");
  await expect(page.getByText("Aquí están tus cortes de la última vez.")).toBeVisible();
});

for (const place of ["a subfolder of the album", "no album"]) {
  test(`keeps the original where the dialog said, from ${place}`, async ({ workDir, launch }) => {
    const album = join(workDir, "album");
    const folder = join(album, "trip");
    await mkdir(folder, { recursive: true });
    const video = join(folder, "match.mp4");
    await makeMatch(video, 30);
    const original = await hash(video);

    const inAlbum = place !== "no album";
    const app = await launch("data");
    const { page } = app;
    if (inAlbum) {
      await app.openFolder(album);
      await expect(page.locator("video")).toBeVisible();
      await page.keyboard.press("Alt+e");
      await expect(page.locator(".timeline")).toBeVisible();
    } else {
      await editFromHome(app, video);
    }
    await settled(app);
    await removeRange(app, "12", "29");
    await page.keyboard.press("Control+e");
    await page.getByLabel("Replace the original").check();
    const hint = page.getByText(/^The original is kept as a backup in /);
    await expect(hint).toBeVisible();
    const told = (await hint.innerText()).replace("The original is kept as a backup in ", "").trim();
    expect(told.startsWith(join(inAlbum ? album : folder, ".quick-media-organizer"))).toBe(true);
    await page.getByRole("button", { name: "Export and replace…" }).click();
    await expect(page.getByRole("alertdialog")).toContainText(told);
    await app.capture(`backup-${inAlbum ? "album" : "loose"}-en`);
    await page.getByRole("button", { name: "Replace", exact: true }).click();
    await expect(page.getByText(/This is the edited video/)).toBeVisible({ timeout: 60_000 });

    const kept = (await readdir(told)).filter((name) => name.endsWith(".mp4"));
    expect(kept).toHaveLength(1);
    expect(await hash(join(told, kept[0]))).toBe(original);
  });
}

test("closing the window waits for the cut that is being saved", async ({ workDir, launch }) => {
  const folder = join(workDir, "one-video");
  await mkdir(folder);
  const video = join(folder, "match.mp4");
  await makeMatch(video, 30);

  const app = await launch("data");
  await editFromHome(app, video);
  await settled(app);
  // A slow disk: what is being saved takes a while to get there.
  await app.page.evaluate(() => {
    const { webview } = /** @type {any} */ (window).chrome;
    const send = webview.postMessage;
    webview.postMessage = (/** @type {unknown} */ message) => {
      const slow = typeof message === "string" && JSON.parse(message).cmd === "save_video_edit";
      setTimeout(() => send.call(webview, message), slow ? 1500 : 0);
    };
  });
  await removeRange(app, "12", "15");
  await removeRange(app, "20", "25");
  const exited = once(app.child, "exit");
  // Asks the window to close, as its X does.
  execFileSync("taskkill", ["/PID", String(app.child.pid)]);
  await exited;

  const again = await launch("data");
  await editFromHome(again, video);
  expect(await parts(again)).toHaveLength(3);
});

test("goes to the editor from a folder and back to the same place", async ({ workDir, launch }) => {
  const folder = join(workDir, "album");
  await mkdir(folder);
  await makeMatch(join(folder, "a.mp4"), 30);
  await makeMatch(join(folder, "b.mp4"), 40);
  for (const [index, name] of ["a.mp4", "b.mp4"].entries()) {
    const date = new Date(Date.UTC(2024, 0, 1, 10, index));
    await utimes(join(folder, name), date, date);
  }
  const app = await launch("data");
  const { page } = app;
  await app.openFolder(folder);
  await expect(page.locator("video")).toBeVisible();
  await page.keyboard.press("ArrowRight");
  await expect(page.locator("video")).toHaveAttribute("data-media", /b\.mp4/);
  await settled(app);
  await app.capture("trim-panel-en");

  await page.locator("video").evaluate((/** @type {HTMLVideoElement} */ video) => {
    video.pause();
    video.currentTime = 21;
  });
  await settled(app);
  await page.locator(".trim-handle-end").fill("35");
  await page.locator("video").evaluate((/** @type {HTMLVideoElement} */ video) => (video.currentTime = 21));
  await settled(app);
  // In the name field it is a letter.
  await page.locator("#rename-input").press("e");
  await expect(page.locator("#rename-input")).toHaveValue("e");
  await page.getByRole("button", { name: "Open in the editor" }).click();
  await expect(page.getByLabel("Current time")).toHaveValue("0:00:21.000");
  expect(await parts(app)).toEqual([["0:00:00.000", "0:00:35.000", "0:00:35.000"]]);

  // Nothing of the folder behind answers.
  const behind = JSON.stringify(await invoke(app, "get_state"));
  for (const keys of ["F2", "Enter", "[", "]", "Control+d", "Control+f", "Control+Space", "Control+b", "Control+o", "Control+m"]) {
    await page.keyboard.press(keys);
  }
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(JSON.stringify(await invoke(app, "get_state"))).toBe(behind);
  expect(await parts(app)).toHaveLength(1);

  await goTo(app, "27");
  await page.keyboard.press("i");
  await page.keyboard.press("Escape");
  await expect(page.locator(".timeline")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.locator("video")).toHaveAttribute("data-media", /b\.mp4/);
  await expect(page.locator("#rename-input")).toHaveValue("e");
  await expect
    .poll(() => page.locator("video").evaluate((/** @type {HTMLVideoElement} */ video) => video.currentTime))
    .toBeGreaterThan(26.9);

  await page.locator("video").focus();
  await page.keyboard.press("e");
  await expect(page.getByText("Your cuts from last time are here.")).toBeVisible();
  const [workspace] = /** @type {any[]} */ (await invoke(app, "list_workspaces"));
  const edits = join(app.dataDir, "workspaces", workspace.id, "edits");
  const [saved] = await readdir(edits);
  expect(JSON.parse(await readFile(join(edits, saved), "utf8")).source).toBe("b.mp4");

  // Written by a newer version of the app: never overwritten.
  await page.keyboard.press("Escape");
  await expect(page.locator(".workspace")).toBeVisible();
  const newer = JSON.stringify({ schema_version: 99 });
  await writeFile(join(edits, saved), newer);
  await page.locator("video").focus();
  await page.keyboard.press("e");
  await removeRange(app, "0", "5");
  await expect(page.getByText("Cuts not saved")).toBeVisible();
  await app.capture("not-saved-en");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("alertdialog")).toContainText("could not be saved");
  await app.capture("leave-unsaved-en");
  await page.getByRole("button", { name: "Leave without saving" }).click();
  await expect(page.locator(".workspace")).toBeVisible();
  expect(await readFile(join(edits, saved), "utf8")).toBe(newer);
});
