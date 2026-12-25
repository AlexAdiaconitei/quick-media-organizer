/**
 * Captures the grid and the editor for the README and the web site. Both need
 * the real app, unlike what `pnpm capture-screenshots` shows with canned data.
 *
 * Usage, with ffmpeg on the PATH and an app that was already built:
 *   QMO_E2E_EXE=<path to the app> node scripts/capture-app-screenshots.mjs
 *
 * The files are made from the demo photo and video, in a temporary folder.
 * Neither screen shows where that is.
 */
import { execFile } from "node:child_process";
import { mkdir, mkdtemp, rm, utimes, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { promisify } from "node:util";

import { App } from "../e2e/app.mjs";
import { editFromHome, goTo, settled } from "../e2e/match.mjs";

const run = promisify(execFile);
const ROOT = join(import.meta.dirname, "..");
const OUT_DIR = join(ROOT, "docs", "screenshots");
const PHOTO = join(ROOT, "static", "demo-sunset.jpg");
const VIDEO = join(ROOT, "static", "demo-video.mp4");
const VIEWPORT = { width: 1320, height: 900, deviceScaleFactor: 2, mobile: false };

/** Name, source, filter and when it was taken. @type {[string, "beach" | "park", string, string][]} */
const PHOTOS = [
  ["IMG_4521.jpg", "beach", "null", "2024-08-12T19:42"],
  ["IMG_4522.jpg", "beach", "crop=iw:iw*3/4:0:ih*0.15", "2024-08-12T19:44"],
  ["IMG_4523.jpg", "beach", "crop=iw*0.7:iw*0.52:iw*0.3:ih*0.5,hflip", "2024-08-12T19:47"],
  ["IMG_4524.jpg", "beach", "crop=iw*0.8:iw*0.6:0:ih*0.02,eq=brightness=-0.08", "2024-08-12T19:51"],
  ["IMG_4530.jpg", "beach", "crop=iw*0.6:iw*0.45:iw*0.2:ih*0.62", "2024-08-12T19:58"],
  ["IMG_4544.jpg", "park", "null", "2024-08-14T11:05"],
  ["IMG_4545.jpg", "park", "crop=iw:iw*3/4:0:ih*0.6", "2024-08-14T11:06"],
  ["IMG_4551.jpg", "park", "crop=iw*0.8:iw*0.6:iw*0.2:ih*0.1,hflip", "2024-08-14T11:12"],
  ["IMG_4552.jpg", "park", "crop=iw:iw*3/4:0:ih*0.35,eq=saturation=0", "2024-08-14T11:13"],
];
/** @type {[string, "beach" | "park", number, string][]} */
const VIDEOS = [
  ["VID_0231.mp4", "beach", 14, "2024-08-12T20:03"],
  ["VID_0240.mp4", "park", 41, "2024-08-14T11:20"],
];

/** @param {string[]} args */
const ffmpeg = (args) => run("ffmpeg", ["-v", "error", "-y", ...args]);

/** @param {string} file @param {string} date */
const dated = (file, date) => utimes(file, new Date(date), new Date(date));

/** Moves over the picture. @param {number} seconds */
const pan = (seconds) => `crop=iw:iw*9/16:0:(ih-iw*9/16)*t/${seconds},scale=1280:720,setsar=1,fps=30,format=yuv420p`;

/** @param {string} file @param {"beach" | "park"} source @param {number} seconds */
async function makeVideo(file, source, seconds) {
  const input = source === "beach" ? ["-loop", "1", "-i", PHOTO] : ["-stream_loop", "-1", "-i", VIDEO];
  await ffmpeg([...input, "-f", "lavfi", "-i", "anoisesrc=color=brown:amplitude=0.3",
    "-map", "0:v:0", "-map", "1:a:0", "-t", `${seconds}`, "-vf", pan(seconds),
    "-c:v", "libx264", "-preset", "veryfast", "-g", "60", "-c:a", "aac", file]);
}

/** @param {App} app @param {string} name */
async function shoot(app, name) {
  const session = await app.page.context().newCDPSession(app.page);
  await session.send("Emulation.setDeviceMetricsOverride", VIEWPORT);
  await app.page.waitForTimeout(2500);
  const { data } = await session.send("Page.captureScreenshot", { format: "png" });

  await writeFile(join(OUT_DIR, name), Buffer.from(data, "base64"));
}

const work = await mkdtemp(join(tmpdir(), "qmo-u2-shots-"));
/** @type {App | undefined} */
let app;
try {
  const album = join(work, "Summer 2024");
  for (const folder of ["trips/portugal", "family", "paperwork"]) {
    await mkdir(join(album, folder), { recursive: true });
  }
  for (const [name, source, filter, date] of PHOTOS) {
    const file = join(album, name);
    await ffmpeg(["-i", source === "beach" ? PHOTO : VIDEO, "-frames:v", "1", "-vf", filter, "-q:v", "3", file]);
    await dated(file, date);
  }
  for (const [name, source, seconds, date] of VIDEOS) {
    await makeVideo(join(album, name), source, seconds);
    await dated(join(album, name), date);
  }

  app = await App.launch({
    dataDir: join(work, "data"),
    settings: {
      locale: "en",
      first_run_completed: true,
      favorite_folders: ["trips/portugal", "family"],
    },
  });
  const { page } = app;
  await page.setViewportSize({ width: VIEWPORT.width, height: VIEWPORT.height });
  await app.openFolder(album);
  await page.locator(".preview-media").waitFor();
  await page.keyboard.press("Alt+g");
  await page.locator(".media-tile").first().waitFor();
  await page.keyboard.press("Home");
  for (let step = 0; step < 3; step += 1) await page.keyboard.press("Shift+ArrowRight");
  await shoot(app, "grid.png");

  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Home" }).click();
  await editFromHome(app, join(album, "VID_0240.mp4"));
  await settled(app);
  for (const [from, to] of [["0:07", "0:12.5"], ["0:23", "0:29"]]) {
    await goTo(app, from);
    await page.keyboard.press("i");
    await goTo(app, to);
    await page.keyboard.press("o");
    await page.keyboard.press("Delete");
  }
  await goTo(app, "0:17");
  await settled(app);
  await shoot(app, "editor.png");
  console.log("Screenshots saved to docs/screenshots/");
} finally {
  await app?.close();
  await rm(work, { recursive: true, force: true, maxRetries: 20, retryDelay: 250 });
}
