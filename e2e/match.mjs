/** A made-up match, and what the tests of the editor do with one. */
import { execFile } from "node:child_process";
import { createHash } from "node:crypto";
import { once } from "node:events";
import { createReadStream } from "node:fs";
import { promisify } from "node:util";
import { expect } from "playwright/test";

export const run = promisify(execFile);
const KEYFRAME_SECONDS = 10;

/** @param {string} file */
export async function hash(file) {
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
export async function makeMatch(file, seconds) {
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

/** @param {string} file */
export async function durations(file) {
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
export async function soundDelays(file, at) {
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
export async function editFromHome(app, video) {
  await app.answerVideoDialog(video);
  await app.page.getByRole("button", { name: /^(Edit a video|Editar un vídeo)…$/ }).click();
  await expect(app.page.locator(".timeline")).toBeVisible();
}

/** @param {import("./app.mjs").App} app @param {string} time */
export async function goTo(app, time) {
  await app.page.getByRole("textbox", { name: /^(Current time|Tiempo actual)$/ }).fill(time);
  await app.page.keyboard.press("Enter");
}

/** The answer comes when every pixel of the video is there. @param {import("./app.mjs").App} app */
export const settled = (app) =>
  app.page.waitForFunction(() => {
    const video = document.querySelector("video");
    return !!video && video.readyState >= 2 && !video.seeking;
  });

/** @param {import("./app.mjs").App} app @param {string} from @param {string} to */
export async function removeRange(app, from, to) {
  await goTo(app, from);
  await app.page.keyboard.press("i");
  await goTo(app, to);
  await app.page.keyboard.press("o");
  await app.page.keyboard.press("Delete");
}
