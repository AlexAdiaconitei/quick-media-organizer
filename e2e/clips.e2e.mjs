import { mkdir, open, readdir, stat, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { expect } from "playwright/test";

import { test } from "./app.mjs";
import { durations, editFromHome, goTo, hash, makeMatch, run, settled, soundDelays } from "./match.mjs";

const SPANISH = { settings: { locale: "es", first_run_completed: true } };

/** @param {import("./app.mjs").App} app */
const clips = (app) => app.page.locator("li.clip");
/** @param {import("./app.mjs").App} app */
const takeClips = (app) => app.page.getByRole("button", { name: /^(Take clips|Sacar clips)/ }).click();

/** @param {import("./app.mjs").App} app @param {number} from @param {number} to */
async function addClip(app, from, to) {
  await goTo(app, `${from}`);
  await app.page.keyboard.press("i");
  await goTo(app, `${to}`);
  await app.page.keyboard.press("o");
  await app.page.keyboard.press("c");
}

/** Name, start, end and length of each clip. @param {import("./app.mjs").App} app */
const listed = (app) =>
  clips(app).evaluateAll((rows) =>
    rows.map((row) =>
      [...row.querySelectorAll('input[type="text"]')].map((input) => /** @type {HTMLInputElement} */ (input).value),
    ),
  );

const PICTURE = 64 * 36 * 3;

/** @param {string} file @param {string[]} [before] @param {string[]} [after] */
async function pictures(file, before = [], after = []) {
  const { stdout } = await run(
    "ffmpeg",
    ["-v", "error", ...before, "-i", file, ...after, "-pix_fmt", "rgb24", "-f", "rawvideo", "-"],
    { encoding: "buffer", maxBuffer: 1e8 },
  );
  const bytes = /** @type {Buffer} */ (/** @type {unknown} */ (stdout));
  return Array.from({ length: bytes.length / PICTURE }, (_, index) =>
    bytes.subarray(index * PICTURE, (index + 1) * PICTURE),
  );
}

/**
 * Checks which second of the original each moment of a result shows. A copied
 * piece can end a few frames late, and that delays the ones after it.
 *
 * @param {string} file @param {string} original @param {[number, number][]} moments
 */
async function expectShown(file, original, moments) {
  const known = await pictures(original, [], ["-vf", "fps=10,scale=64:36"]);
  for (const [at, second] of moments) {
    const [shown] = await pictures(file, ["-ss", `${at}`], ["-frames:v", "1", "-vf", "scale=64:36"]);
    const distances = known.map((picture) =>
      shown.reduce((sum, value, index) => sum + Math.abs(value - picture[index]), 0),
    );
    const seen = distances.indexOf(Math.min(...distances)) / 10;
    expect(Math.abs(seen - second), `at ${at} it shows ${seen}`).toBeLessThan(0.7);
  }
}

test("takes five clips out of a match, two of them over each other", async ({ workDir, launch }) => {
  const folder = join(workDir, "one-match");
  await mkdir(folder);
  const match = join(folder, "match.mp4");
  await makeMatch(match, 60);
  await writeFile(join(folder, "match_04.mp4"), "mine");
  const [original, before] = await Promise.all([hash(match), stat(match)]);

  const app = await launch("data");
  const { page } = app;
  await editFromHome(app, match);
  await settled(app);
  await takeClips(app);
  await app.capture("clips-empty-en");
  await addClip(app, 40, 46);
  await addClip(app, 10, 18);
  // Over the one before.
  await addClip(app, 13, 24);
  await clips(app).nth(1).getByRole("button", { name: "Duplicate clip 2" }).click();
  await page.getByRole("textbox", { name: "Length of clip 3" }).fill("2");
  await page.keyboard.press("Enter");
  // The last one, dragging from 50 to 55 s.
  const track = await page.locator(".track").boundingBox();
  if (!track) throw new Error("there is no track");
  const at = (/** @type {number} */ second) => track.x + (track.width * second) / 60;
  await page.keyboard.down("Alt");
  await page.mouse.move(at(50), track.y + 60);
  await page.mouse.down();
  await page.mouse.move(at(55), track.y + 60, { steps: 6 });
  await page.waitForTimeout(100);
  await page.mouse.up();
  await page.keyboard.up("Alt");
  await expect(clips(app)).toHaveCount(5);
  await page.getByLabel("Name of clip 1").fill("goal 1/0");
  await page.keyboard.press("Enter");
  await page.getByRole("textbox", { name: "Start of clip 5" }).fill("50");
  await page.keyboard.press("Enter");
  await page.getByRole("textbox", { name: "End of clip 5" }).fill("55");
  await page.keyboard.press("Enter");

  const clock = (/** @type {number} */ second) => `0:00:${String(second).padStart(2, "0")}.000`;
  const expected = /** @type {[string, number, number][]} */ ([
    ["goal 1/0", 40, 46], ["match_02", 10, 18], ["match_03", 10, 12], ["match_04", 13, 24], ["match_05", 50, 55],
  ]);
  expect(await listed(app)).toEqual(
    expected.map(([name, from, to]) => [name, clock(from), clock(to), clock(to - from)]),
  );
  await expect(page.getByText("Starts 3.0 s earlier")).toBeVisible();
  await expect(page.getByText("Clips saved")).toBeVisible();
  await page.waitForTimeout(300);
  await app.capture("clips-en");

  await page.keyboard.press("Control+e");
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByText("“goal 1/0” is not valid in Windows → goal 10.mp4")).toBeVisible();
  await expect(dialog.getByText("“match_04” already exists → match_04 (2).mp4")).toBeVisible();
  await expect(dialog.getByText("Replace the original")).toHaveCount(0);
  await app.capture("clips-export-en");
  await page.keyboard.press("Enter");
  await expect(page.getByText("5 of 5 clips exported")).toBeVisible({ timeout: 60_000 });
  await app.capture("clips-exported-en");

  expect(await readdir(folder)).toEqual([
    "goal 10.mp4", "match.mp4", "match_02.mp4", "match_03.mp4", "match_04 (2).mp4", "match_04.mp4", "match_05.mp4",
  ]);
  // There is a keyframe every 10 s, and the fourth starts at 13.
  const lengths = { "goal 10": 6, match_02: 8, match_03: 2, "match_04 (2)": 14, match_05: 5 };
  for (const [name, length] of Object.entries(lengths)) {
    const { whole, video, audio } = await durations(join(folder, `${name}.mp4`));
    expect(Math.abs(whole - length), name).toBeLessThan(0.2);
    expect(Math.abs(video - audio), name).toBeLessThan(0.15);
  }
  await expectShown(join(folder, "match_04 (2).mp4"), match, [[0.5, 10.5], [12.5, 22.5]]);
  expect(await hash(match)).toBe(original);
  expect((await stat(match)).mtimeMs).toBe(before.mtimeMs);

  // They are not used up, and are there the next time.
  const kept = await listed(app);
  await page.keyboard.press("Escape");
  await editFromHome(app, match);
  await expect(page.getByText("Your clips from last time are here.")).toBeVisible();
  expect(await listed(app)).toEqual(kept);
});

test("joins three clips in another order, fast and exact", async ({ workDir, launch }) => {
  const folder = join(workDir, "one-match");
  await mkdir(folder);
  const match = join(folder, "match.mp4");
  await makeMatch(match, 60);

  const app = await launch("data", SPANISH);
  const { page } = app;
  await editFromHome(app, match);
  await settled(app);
  await takeClips(app);
  await addClip(app, 3, 10);
  await addClip(app, 20, 28);
  await addClip(app, 42, 50);
  await addClip(app, 55, 57);
  // These lines come a moment later, and must not move the rows under the pointer.
  await expect(clips(app).locator(".early")).toHaveCount(3);
  const heights = await clips(app).evaluateAll((rows) => rows.map((row) => row.getBoundingClientRect().height));
  expect(new Set(heights).size).toBe(1);
  // The third goes first by dragging, and the first goes last with the keyboard.
  const grip = (/** @type {number} */ number) => page.getByRole("button", { name: `Mover el clip ${number}:` });
  const [third, first] = await Promise.all([grip(3).boundingBox(), clips(app).nth(0).boundingBox()]);
  if (!third || !first) throw new Error("the list is not on screen");
  await page.mouse.move(third.x + 8, third.y + 8);
  await page.mouse.down();
  await page.mouse.move(third.x + 8, first.y + 4, { steps: 8 });
  await page.mouse.up();
  const starts = async () => (await listed(app)).map(([, start]) => Number(start.slice(-6)));
  await expect.poll(starts).toEqual([42, 3, 20, 55]);
  await grip(2).focus();
  await page.keyboard.press("ArrowDown");
  await expect(grip(3)).toBeFocused();
  expect(await starts()).toEqual([42, 20, 3, 55]);
  for (const number of [1, 2, 3]) await page.getByLabel(`Elegir el clip ${number} para exportar`).check();
  await app.capture("clips-order-es");

  await page.keyboard.press("Control+e");
  await expect(page.getByLabel("Solo los elegidos (3)")).toBeChecked();
  await page.getByLabel("Un solo vídeo, en el orden de la lista").check();
  await expect(page.getByText("Se llamará match_clips.mp4")).toBeVisible();
  await app.capture("clips-join-es");
  await page.keyboard.press("Enter");
  await expect(page.getByText("Exportado como «match_clips.mp4»")).toBeVisible({ timeout: 60_000 });

  const reference = (await soundDelays(match, 20.2))[0];
  /** @param {string} name @param {number} length @param {[number, number][]} moments */
  const check = async (name, length, moments) => {
    const file = join(folder, name);
    const { whole, video, audio } = await durations(file);
    expect(Math.abs(whole - length)).toBeLessThan(0.5);
    expect(Math.abs(video - audio)).toBeLessThan(0.15);
    await expectShown(file, match, moments);
    for (const from of [0.2, length - 7.8]) {
      for (const delay of await soundDelays(file, from)) expect(Math.abs(delay - reference)).toBeLessThan(0.05);
    }
  };
  // From the keyframes at 40, 20 and 0 s.
  await check("match_clips.mp4", 28, [[1.5, 41.5], [8.5, 48.5], [11.5, 21.5], [19.5, 1.5], [26.5, 8.5]]);

  await page.keyboard.press("Control+e");
  await page.getByRole("radio", { name: /^Exacto/ }).check();
  await expect(page.getByText("«match_clips» ya existe → match_clips (2).mp4")).toBeVisible();
  await page.getByRole("button", { name: "Exportar", exact: true }).click();
  await expect(page.getByText("Exportado como «match_clips (2).mp4»")).toBeVisible({ timeout: 60_000 });
  await check("match_clips (2).mp4", 23, [[1.5, 43.5], [9.5, 21.5], [17.5, 4.5], [21.5, 8.5]]);
});

test("a clip that fails stops no other, and is tried again alone", async ({ workDir, launch }) => {
  const folder = join(workDir, "one-match");
  await mkdir(folder);
  const match = join(folder, "match.mp4");
  await makeMatch(match, 60);
  // A scratch on the disk, in the picture at 30 s.
  const { stdout } = await run("ffprobe", [
    "-v", "error", "-select_streams", "v", "-read_intervals", "30%+0.1", "-show_entries", "packet=pos,size,flags", "-of", "csv=p=0", match,
  ]);
  const [size, position] = stdout.split("\n")[0].split(",").map(Number);
  const file = await open(match, "r+");
  await file.write(Buffer.alloc(400, 0x55), 0, 400, position + Math.floor(size / 2));
  await file.close();

  const app = await launch("data", SPANISH);
  const { page } = app;
  await editFromHome(app, match);
  await settled(app);
  await goTo(app, "5");
  await page.keyboard.press("i");
  await goTo(app, "9");
  await page.keyboard.press("o");
  await page.keyboard.press("Delete");
  await takeClips(app);
  await addClip(app, 0, 5);
  await addClip(app, 30, 34);
  await addClip(app, 50, 55);
  await page.keyboard.press("Control+e");
  await page.keyboard.press("Enter");
  await expect(page.getByText("2 de 3 clips exportados")).toBeVisible({ timeout: 60_000 });
  await app.capture("clips-failed-es");
  expect(await readdir(folder)).toEqual(["match.mp4", "match_01.mp4", "match_03.mp4"]);
  const done = await Promise.all(["match_01.mp4", "match_03.mp4"].map((name) => stat(join(folder, name))));

  await page.getByRole("button", { name: "Exportar con corte exacto" }).click();
  await expect(page.getByText("Exportado como «match_02.mp4»")).toBeVisible({ timeout: 60_000 });
  expect(await readdir(folder)).toEqual(["match.mp4", "match_01.mp4", "match_02.mp4", "match_03.mp4"]);
  const after = await Promise.all(["match_01.mp4", "match_03.mp4"].map((name) => stat(join(folder, name))));
  expect(after.map(({ ctimeMs, size: bytes }) => [ctimeMs, bytes])).toEqual(
    done.map(({ ctimeMs, size: bytes }) => [ctimeMs, bytes]),
  );

  // The cuts of the other mode are as they were.
  await page.getByRole("button", { name: "Quitar partes" }).click();
  await expect(page.locator("li.part")).toHaveCount(2);
  await page.getByRole("button", { name: /^Sacar clips/ }).click();
  await expect(clips(app)).toHaveCount(3);
});

test("plays the clips one after another", async ({ workDir, launch }) => {
  const match = join(workDir, "match.mp4");
  await makeMatch(match, 60);
  const app = await launch("data");
  const { page } = app;
  await editFromHome(app, match);
  await settled(app);
  await takeClips(app);
  await addClip(app, 40, 42);
  await addClip(app, 58, 60);
  await addClip(app, 5, 7);
  await page.evaluate(() => {
    const shown = /** @type {number[]} */ ([]);
    Object.assign(window, { shown });
    const video = /** @type {HTMLVideoElement} */ (document.querySelector("video"));
    const follow = (/** @type {number} */ _, /** @type {VideoFrameCallbackMetadata} */ { mediaTime }) => {
      shown.push(mediaTime);
      video.requestVideoFrameCallback(follow);
    };
    video.requestVideoFrameCallback(follow);
  });
  await page.keyboard.press("p");
  await expect(page.getByText("Playing clip 1")).toBeVisible();
  await app.capture("clips-playing-en");
  await expect(page.getByText("Playing clip 2")).toBeVisible({ timeout: 20_000 });
  await expect(page.getByText("Playing clip 3")).toBeVisible({ timeout: 20_000 });
  await expect(page.getByText(/Playing clip/)).toBeHidden({ timeout: 20_000 });
  const shown = /** @type {number[]} */ (await page.evaluate(() => /** @type {any} */ (window).shown));
  const order = shown
    .map((time) => Math.floor(time / 10) * 10)
    .filter((tens, index, all) => tens !== all[index - 1]);
  expect(order.slice(-3)).toEqual([40, 50, 0]);
  expect(Math.max(...shown.slice(shown.findLastIndex((time) => time > 10) + 1))).toBeLessThan(7.1);
});
