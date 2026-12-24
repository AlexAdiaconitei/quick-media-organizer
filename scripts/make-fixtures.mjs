#!/usr/bin/env node
/**
 * Generates synthetic media for tests. Nothing here comes from a real album.
 *
 *   node scripts/make-fixtures.mjs [--out <folder>] [--images <n>] [--long]
 *
 * Without --out it creates a new temporary folder. The last line printed is
 * the path of the generated folder:
 *
 *   album/    images and short clips, ready to open in the app
 *   long/     match-2h.mp4, only with --long
 *
 * Every clip shows its own running time and beeps once a second, so a cut can
 * be checked for position and for audio sync. Needs ffmpeg in PATH, or its
 * path in QMO_FFMPEG.
 */
import { execFile } from "node:child_process";
import { mkdir, mkdtemp, readdir, stat, utimes } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs, promisify } from "node:util";

const run = promisify(execFile);
const ffmpeg = process.env.QMO_FFMPEG || "ffmpeg";

const FPS = 30;
export const KEYFRAME_SECONDS = 10;
const CLIP_SECONDS = 30;
const LONG_SECONDS = 2 * 60 * 60;
/** Fixed start date, so sorting by date gives the same order on every run. */
const FIRST_SHOT = Date.UTC(2024, 0, 1, 10);

/** @param {string[]} args */
const encode = (args) =>
  run(ffmpeg, ["-hide_banner", "-loglevel", "error", "-nostdin", "-n", ...args]);

/** @param {number} seconds @param {string} size */
const picture = (seconds, size) => [
  "-f", "lavfi", "-i", `testsrc2=size=${size}:rate=${FPS}:duration=${seconds}`,
];
/** @param {number} seconds */
const beeps = (seconds) => [
  "-f", "lavfi", "-i", `sine=frequency=440:beep_factor=4:sample_rate=48000:duration=${seconds}`,
];

const GOP = FPS * KEYFRAME_SECONDS;
const H264 = [
  "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-bf", "2",
  "-g", `${GOP}`, "-keyint_min", `${GOP}`, "-sc_threshold", "0",
];
const HEVC = [
  "-c:v", "libx265", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-tag:v", "hvc1",
  "-x265-params", `keyint=${GOP}:min-keyint=${GOP}:scenecut=0:log-level=error`,
];
const AAC = ["-c:a", "aac", "-b:a", "96k"];

/** @param {string} album @param {number} count */
async function makeImages(album, count) {
  if (count === 0) return;
  await encode([
    "-f", "lavfi", "-i", "testsrc2=size=640x480:rate=1",
    "-frames:v", `${count}`, "-q:v", "5",
    join(album, "IMG_%04d.jpg"),
  ]);
}

/** @param {string} album */
async function makeClips(album) {
  const clip = [...picture(CLIP_SECONDS, "640x360"), ...beeps(CLIP_SECONDS)];
  const h264 = join(album, "VID_0001_h264.mp4");
  await encode([...clip, ...H264, ...AAC, h264]);

  await Promise.all([
    encode(["-i", h264, "-c", "copy", join(album, "VID_0002_mkv.mkv")]),
    encode(["-i", h264, "-an", "-c", "copy", join(album, "VID_0003_no-audio.mp4")]),
    encode(["-display_rotation", "90", "-i", h264, "-c", "copy", join(album, "VID_0004_rotated.mp4")]),
    encode([...clip, ...HEVC, ...AAC, join(album, "VID_0005_hevc.mp4")]),
  ]);
}

/** Dates every file one minute after the previous one, in name order. */
async function setDates(/** @type {string} */ album) {
  const names = (await readdir(album)).sort();
  await Promise.all(
    names.map((name, index) => {
      const date = new Date(FIRST_SHOT + index * 60_000);
      return utimes(join(album, name), date, date);
    }),
  );
}

/** @param {string} dir */
async function prepareOutput(dir) {
  await mkdir(dir, { recursive: true });
  if ((await readdir(dir)).length > 0) {
    throw new Error(`${dir} is not empty; fixtures are only written to a new or empty folder.`);
  }
}

/**
 * @param {{ out?: string, images?: number, clips?: boolean, long?: boolean }} [options]
 * @returns {Promise<{ root: string, album: string, long: string | null }>}
 */
export async function makeFixtures({ out, images = 300, clips = true, long = false } = {}) {
  const root = out ? resolve(out) : await mkdtemp(join(tmpdir(), "qmo-fixtures-"));
  await prepareOutput(root);

  const album = join(root, "album");
  await mkdir(album);
  await Promise.all([makeImages(album, images), clips ? makeClips(album) : null]);
  await setDates(album);

  let longVideo = null;
  if (long) {
    await mkdir(join(root, "long"));
    longVideo = join(root, "long", "match-2h.mp4");
    await encode([
      ...picture(LONG_SECONDS, "640x360"), ...beeps(LONG_SECONDS),
      ...H264, "-preset", "ultrafast", "-bf", "2", ...AAC, longVideo,
    ]);
  }
  return { root, album, long: longVideo };
}

async function main() {
  const { values } = parseArgs({
    options: {
      out: { type: "string" },
      images: { type: "string", default: "300" },
      long: { type: "boolean", default: false },
    },
  });
  const images = Number(values.images);
  if (!Number.isInteger(images) || images < 0 || images > 9999) {
    throw new Error("--images must be a whole number between 0 and 9999.");
  }

  const { root, album, long } = await makeFixtures({ out: values.out, images, long: values.long });
  console.log(`${(await readdir(album)).length} files in ${album}`);
  if (long) console.log(`${long} (${Math.round((await stat(long)).size / 1e6)} MB)`);
  console.log(root);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main().catch((error) => {
    console.error(error.message);
    process.exitCode = 1;
  });
}
