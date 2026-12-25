import { execFile, spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { once } from "node:events";
import { mkdir, readdir, readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { promisify } from "node:util";
import { expect } from "playwright/test";

import { makeFixtures } from "../scripts/make-fixtures.mjs";
import { test } from "./app.mjs";

/** @param {string} file */
const hash = async (file) => createHash("sha256").update(await readFile(file)).digest("hex");

/**
 * Another program that lets the file be read but not replaced.
 *
 * @param {string} file
 */
async function openElsewhere(file) {
  const script = "$f = [IO.File]::Open($env:QMO_LOCK, 'Open', 'Read', 'Read'); 'open'; [Console]::ReadLine()";
  const child = spawn("powershell", ["-NoProfile", "-Command", script], {
    env: { ...process.env, QMO_LOCK: file },
  });
  await once(child.stdout, "data");
  return async () => {
    const closed = once(child, "exit");
    child.stdin.end("\n");
    await closed;
  };
}

const MESSAGES = {
  en: {
    early: /starts 4\.0 s before your marker.*Extra data tracks/,
    refused: /cannot be cut there without re-encoding/,
    inUse: /Another program is using this video/,
    kept: /is now “match \(2\)\.mov”/,
  },
  es: {
    early: /Empieza 4\.0 s antes de tu marca.*pistas de datos adicionales/,
    refused: /no se puede cortar ahí sin recodificar/,
    inUse: /Otro programa está usando este vídeo/,
    kept: /ahora es «match \(2\)\.mov»/,
  },
};

// The clip has a keyframe every 10 s.
for (const [locale, messages] of Object.entries(MESSAGES)) {
  test(`trims a video, explains where it starts and undoes it (${locale})`, async ({ workDir, launch }) => {
    const { album } = await makeFixtures({ out: join(workDir, "media"), images: 0 });
    const folder = join(workDir, "one-video");
    await mkdir(folder);
    // With a time code track, which the cut cannot keep.
    const clip = join(folder, "match.mov");
    await promisify(execFile)("ffmpeg", [
      "-v", "error", "-i", join(album, "VID_0001_h264.mp4"),
      "-c", "copy", "-timecode", "01:00:00:00", clip,
    ]);
    const original = await hash(clip);

    const app = await launch("data", { settings: { locale, first_run_completed: true } });
    /** Set QMO_SHOTS to a folder to keep pictures of every message. */
    const picture = async (/** @type {string} */ name) => {
      if (!process.env.QMO_SHOTS) return;
      for (const [width, height] of [[900, 600], [1320, 900]]) {
        await app.page.setViewportSize({ width, height });
        await app.page.screenshot({ path: join(process.env.QMO_SHOTS, `${name}-${locale}-${width}.png`) });
      }
    };
    await app.openFolder(folder);
    const start = app.page.locator(".trim-handle-start");
    const end = app.page.locator(".trim-handle-end");
    const apply = app.page.locator(".trim-actions .primary-btn");
    await expect.poll(() => end.inputValue().then(Number)).toBeGreaterThan(29);

    // The only keyframe before 6 s is the first one: nothing could be removed.
    await start.fill("6");
    await apply.click();
    await expect(app.page.getByText(messages.refused)).toBeVisible();
    expect(await hash(clip)).toBe(original);
    await picture("refused");

    await start.fill("14");
    const release = await openElsewhere(clip);
    await apply.click();
    await expect(app.page.getByText(messages.inUse)).toBeVisible();
    await picture("in-use");
    await release();
    expect(await hash(clip)).toBe(original);

    await apply.click();
    await expect(app.page.getByText(messages.early)).toBeVisible();
    await picture("early");
    expect(await hash(clip)).not.toBe(original);
    await expect.poll(() => end.inputValue().then(Number)).toBeLessThan(21);

    await app.page.keyboard.press("Control+z");
    await expect.poll(() => hash(clip).catch(() => "")).toBe(original);
    await expect(app.page.locator(".trim-applied")).toBeHidden();
    await picture("undone");
    expect(await readdir(folder)).toEqual([".quick-media-organizer", "match.mov"]);

    // Edited in another program after trimming: undo must not lose it.
    await expect.poll(() => end.inputValue().then(Number)).toBeGreaterThan(29);
    await start.fill("14");
    await apply.click();
    await expect(app.page.getByText(messages.early)).toBeVisible();
    await writeFile(clip, "edited elsewhere");
    await app.page.keyboard.press("Control+z");
    await expect(app.page.getByText(messages.kept)).toBeVisible();
    await picture("kept");
    expect(await hash(clip)).toBe(original);
    expect(await readFile(join(folder, "match (2).mov"), "utf8")).toBe("edited elsewhere");
  });
}
