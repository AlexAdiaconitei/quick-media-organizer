import { createHash } from "node:crypto";
import { mkdir, readdir, readFile, rename } from "node:fs/promises";
import { join } from "node:path";
import { expect } from "playwright/test";

import { makeFixtures } from "../scripts/make-fixtures.mjs";
import { test } from "./app.mjs";

/** @param {string} file */
const hash = async (file) => createHash("sha256").update(await readFile(file)).digest("hex");

const MESSAGES = {
  en: { early: /starts 4\.0 s before your marker/, refused: /cannot be cut there without re-encoding/ },
  es: { early: /Empieza 4\.0 s antes de tu marca/, refused: /no se puede cortar ahí sin recodificar/ },
};

// The clip has a keyframe every 10 s.
for (const [locale, messages] of Object.entries(MESSAGES)) {
  test(`trims a video, explains where it starts and undoes it (${locale})`, async ({ workDir, launch }) => {
    const { album } = await makeFixtures({ out: join(workDir, "media"), images: 0 });
    const folder = join(workDir, "one-video");
    await mkdir(folder);
    const clip = join(folder, "match.mp4");
    await rename(join(album, "VID_0001_h264.mp4"), clip);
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
    await apply.click();
    await expect(app.page.getByText(messages.early)).toBeVisible();
    await picture("early");
    expect(await hash(clip)).not.toBe(original);
    await expect.poll(() => end.inputValue().then(Number)).toBeLessThan(21);

    await app.page.keyboard.press("Control+z");
    await expect.poll(() => hash(clip).catch(() => "")).toBe(original);
    expect(await readdir(folder)).toEqual([".quick-media-organizer", "match.mp4"]);
  });
}
