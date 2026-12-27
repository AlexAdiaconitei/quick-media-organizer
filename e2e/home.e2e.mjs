import { execFile } from "node:child_process";
import { cp, mkdir, readdir, rename } from "node:fs/promises";
import { join } from "node:path";
import { promisify } from "node:util";
import { expect } from "playwright/test";

import { invoke, registerFolders, test } from "./app.mjs";

const row = (/** @type {any} */ app, /** @type {string} */ name) =>
  app.page.locator(".workspace-row").filter({ hasText: name });
const selected = (/** @type {any} */ app) => app.page.locator(".workspace-row.selected .name-text");

/** Folders with nothing but one photo each. */
async function smallAlbums(/** @type {string} */ workDir, /** @type {string} */ album, /** @type {string[]} */ names) {
  return Promise.all(
    names.map(async (name) => {
      const path = join(workDir, name);
      await mkdir(path);
      await cp(join(album, "IMG_0001.jpg"), join(path, "IMG_0001.jpg"));
      return path;
    }),
  );
}

const WORDS = {
  en: {
    unavailable: "Not available",
    locate: "Locate folder…",
    ask: "is not where it was",
    differs: "does not look like the same album",
    goOn: "Go on",
    remove: "Remove from list",
    left: "4 left of 5",
    finished: "Finished",
    back: "Home",
  },
  es: {
    unavailable: "No disponible",
    locate: "Localizar carpeta…",
    ask: "no está donde estaba",
    differs: "No parece el mismo álbum",
    goOn: "Continuar",
    remove: "Quitar de la lista",
    left: "Quedan 4 de 5",
    finished: "Terminada",
    back: "Inicio",
  },
};

for (const [locale, words] of Object.entries(WORDS)) {
  test(`a folder that is gone says so and can be located (${locale})`, async ({
    album,
    launch,
    workDir,
  }) => {
    const app = await launch("data", { settings: { locale, first_run_completed: true } });
    const { page } = app;
    await app.capture(`empty-${locale}`);
    await app.openFolder(album);
    await expect(page.locator("img.preview-media")).toBeVisible();
    await invoke(app, "trash_current");
    await page.getByRole("button", { name: words.back, exact: true }).click();
    const folder = row(app, "album");
    await expect(folder).toContainText(words.left);
    await expect(page.locator(".workspace-open")).toBeFocused();

    // Disconnected while Home is on screen: opening it finds out.
    const moved = join(workDir, "moved");
    await expect(() => rename(album, moved)).toPass();
    await page.keyboard.press("Enter");
    const question = page.getByRole("alertdialog");
    await expect(question).toContainText(words.ask);
    await app.capture(`locate-ask-${locale}`);
    await page.keyboard.press("Escape");
    await expect(folder).toContainText(words.unavailable);
    await expect(page.locator(".workspace-open")).toBeFocused();
    await app.capture(`unavailable-${locale}`);

    // Another folder asks first; the right one does not.
    const other = join(workDir, "other");
    await mkdir(other);
    await cp(join(moved, "IMG_0002.jpg"), join(other, "unrelated.jpg"));
    await app.answerFolderDialog(other);
    await folder.getByRole("button", { name: words.locate }).click();
    await expect(question).toContainText(words.differs);
    await expect(question.getByRole("button", { name: words.goOn })).toBeVisible();
    await page.keyboard.press("Escape");
    await app.answerFolderDialog(moved);
    await folder.getByRole("button", { name: words.locate }).click();
    await expect(folder).toContainText(words.left);

    await page.keyboard.press("Enter");
    await expect(page.locator("img.preview-media")).toBeVisible();
    await app.capture(`workspace-${locale}`);
    expect((await invoke(app, "get_state")).stats.trashed).toBe(1);
    await page.keyboard.press("Control+z");
    await expect.poll(() => readdir(moved)).toContain("IMG_0001.jpg");

    // Nothing left: finished, and with a way back.
    await expect(async () => {
      await page.keyboard.press("Control+d");
      await expect(page.locator(".session-complete-card")).toBeVisible({ timeout: 300 });
    }).toPass();
    await page.getByRole("button", { name: words.back, exact: true }).click();
    await expect(folder).toContainText(words.finished);
  });
}

test("the whole list works from the keyboard", async ({ album, launch, workDir }) => {
  const paths = await smallAlbums(workDir, album, ["one", "two", "three", "four"]);
  await registerFolders(join(workDir, "data"), paths);
  const app = await launch("data");
  const { page } = app;
  // Nothing is lit until a key is pressed.
  await expect(page.locator(".workspace-open").first()).toBeVisible();
  expect(await page.evaluate(() => document.activeElement?.tagName)).toBe("BODY");
  await expect(selected(app)).toHaveCount(0);
  await app.capture("home-start");
  await page.keyboard.press("ArrowDown");
  await expect(selected(app)).toHaveText("one");
  await expect(page.locator(".workspace-open").first()).toBeFocused();

  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  await expect(selected(app)).toHaveText("three");
  await page.keyboard.press("End");
  await expect(selected(app)).toHaveText("four");
  await page.keyboard.press("ArrowDown");
  await expect(selected(app)).toHaveText("four");

  // Rename: Escape leaves it, Enter saves it, and the folder keeps its name.
  await page.keyboard.press("F2");
  await page.keyboard.type("nope");
  await page.keyboard.press("Escape");
  await expect(selected(app)).toHaveText("four");
  await page.keyboard.press("F2");
  await page.keyboard.type("Beach");
  await page.keyboard.press("Enter");
  await expect(selected(app)).toHaveText("Beach");
  await expect(page.locator(".selected .workspace-open")).toBeFocused();
  expect(await readdir(workDir)).toContain("four");

  // Leaving the name with the mouse saves it, and the keyboard goes along.
  await page.keyboard.press("F2");
  await page.keyboard.type("Beach 2");
  await page.getByRole("button", { name: "Options" }).focus();
  await expect(selected(app)).toHaveText("Beach 2");
  await expect(page.getByRole("button", { name: "Options" })).toBeFocused();
  await page.locator(".selected .workspace-open").focus();
  await page.keyboard.press("F2");
  await page.keyboard.type("Beach");
  await page.keyboard.press("Enter");
  await expect(selected(app)).toHaveText("Beach");
  await expect(page.locator(".selected .workspace-open")).toBeFocused();

  // Pin from the menu: it goes to the top and stays selected.
  await page.keyboard.press("Tab");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("menu")).toBeVisible();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect(page.locator(".name-text")).toHaveText(["Beach", "one", "two", "three"]);
  await expect(selected(app)).toHaveText("Beach");

  // Cancel really cancels, also with Enter on it.
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Delete");
  const question = page.getByRole("alertdialog");
  await expect(question).toContainText("“one”");
  await question.getByRole("button", { name: "Cancel" }).focus();
  await page.keyboard.press("Enter");
  await expect(question).toHaveCount(0);
  await expect(page.locator(".workspace-row")).toHaveCount(4);
  await page.keyboard.press("Delete");
  await question.getByRole("button", { name: "Remove from list" }).waitFor();
  await page.keyboard.press("Enter");
  await expect(page.locator(".name-text")).toHaveText(["Beach", "two", "three"]);
  await expect(selected(app)).toHaveText("two");
  expect(await readdir(paths[0])).toEqual(["IMG_0001.jpg"]);

  await page.keyboard.press("Enter");
  await expect(page.locator("img.preview-media")).toBeVisible();
  expect((await invoke(app, "get_state")).folder_path).toBe(paths[1]);
  await app.close();

  // Pinned first, and still the last one opened is the one Enter opens.
  const again = await launch("data", { settings: undefined });
  await expect(again.page.locator(".name-text")).toHaveText(["Beach", "two", "three"]);
  await expect(again.page.locator('.workspace-open[aria-current="true"] .name-text')).toHaveText("two");
});

for (const locale of ["en", "es"]) {
  test(`many folders can be searched (${locale})`, async ({ album, launch, workDir }) => {
    const names = ["Boda Álex y Marta", "Camera Roll", "Viaje Portugal 2024", "GoPro", "Partidos", "Familia", "Drone", "Old phone", "Screenshots"];
    const paths = await smallAlbums(workDir, album, names);
    const stats = { renamed: 12, trashed: 340, moved: 95, skipped: 3 };
    const summaries = [[2410, 1204], [60, 0], [800, 790], null, [15, 3]];
    await registerFolders(
      join(workDir, "data"),
      paths.map((path, index) => {
        const counts = summaries[index];
        const summary = counts && { total: counts[0], pending: counts[1], stats };
        return {
          path: index === 4 ? join(workDir, "unplugged", names[index]) : path,
          pinned: index === 2,
          ...(summary ? { summary } : { last_opened_at: index === 3 ? null : undefined }),
        };
      }),
    );
    const app = await launch("data", { settings: { locale, first_run_completed: true } });
    const { page } = app;
    await expect(page.locator(".workspace-row.unavailable")).toHaveCount(1);
    // Every folder that is there shows one of its photos.
    await expect(page.locator(".workspace-row .thumbnail img")).toHaveCount(names.length - 1);
    await expect(page.locator(".workspace-row.unavailable .thumbnail img")).toHaveCount(0);
    await app.capture(`home-${locale}`);
    const openMenu = () => page.locator('.workspace-row:has([aria-current="true"]) .more').click();
    await app.capture(`menu-${locale}`, openMenu);
    // A change of size closes it; Escape does too, back on its row.
    await page.setViewportSize({ width: 1000, height: 700 });
    await expect(page.getByRole("menu")).toHaveCount(0);
    await openMenu();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("menu")).toHaveCount(0);
    await expect(page.locator(".selected .workspace-open")).toBeFocused();
    await page.keyboard.press("Delete");
    await app.capture(`remove-${locale}`);
    await page.keyboard.press("Escape");

    await page.keyboard.press("Control+f");
    await page.keyboard.type("alex marta");
    await expect(page.locator(".name-text")).toHaveText(["Boda Álex y Marta"]);
    await page.keyboard.press("Escape");
    await expect(page.locator(".workspace-row")).toHaveCount(names.length);
    await page.keyboard.press("Control+f");
    await page.keyboard.type("nothing like this");
    await app.capture(`no-matches-${locale}`);
    await page.keyboard.press("Escape");

    // Every row can be brought into view at the smallest size.
    await page.setViewportSize({ width: 900, height: 600 });
    await page.keyboard.press("End");
    await expect(page.locator(".selected")).toBeInViewport({ ratio: 1 });
    const cut = await page.evaluate(() =>
      [...document.querySelectorAll("button, .status, .opened")]
        .filter((element) => element.scrollWidth > element.clientWidth + 1)
        .map((element) => element.textContent?.trim()),
    );
    expect(cut).toEqual([]);

    await page.keyboard.press("?");
    await app.capture(`help-${locale}`);
    await page.keyboard.press("Escape");
    await page.keyboard.press("Control+o");
    await app.capture(`options-${locale}`);
    await page.keyboard.press("Escape");
    await expect(page.getByRole("dialog")).toHaveCount(0);
  });
}

test("folders can be added and dropped, files cannot", async ({ album, launch, workDir }) => {
  const [first, second] = await smallAlbums(workDir, album, ["first", "second"]);
  const app = await launch("data", { settings: { locale: "en" } });
  const { page } = app;
  /** What the window sends when something is dragged from the file explorer. */
  const drag = (/** @type {string} */ type, /** @type {string[]} */ paths) =>
    invoke(app, "plugin:event|emit_to", {
      target: { kind: "Webview", label: "main" },
      event: `tauri://drag-${type}`,
      payload: { paths, position: { x: 100, y: 100 } },
    });

  // Dropping one is also a way to leave the rules.
  await expect(page.locator(".welcome-screen")).toBeVisible();
  await expect(async () => {
    await drag("drop", [first]);
    await expect(row(app, "first")).toBeVisible({ timeout: 500 });
  }).toPass();
  await expect(row(app, "first")).toContainText("Not opened yet");
  expect((await invoke(app, "get_state")).folder_path ?? null).toBeNull();

  await drag("enter", [second]);
  await expect(page.locator(".drop-hint")).toBeVisible();
  await app.capture("drop-en");
  await drag("leave", []);
  await expect(page.locator(".drop-hint")).toHaveCount(0);

  await drag("drop", [join(first, "IMG_0001.jpg")]);
  await expect(page.locator(".toast.error")).toContainText("Only folders");
  await expect(page.locator(".workspace-row")).toHaveCount(1);

  await app.answerFolderDialog(second);
  await page.getByRole("button", { name: "Add folder" }).click();
  await expect(selected(app)).toHaveText("second");
  await expect(page.locator(".workspace-row")).toHaveCount(2);
  await drag("drop", [second]);
  await expect(page.locator(".notice-float .toast")).toContainText("already on your list");
  await expect(page.locator(".workspace-row")).toHaveCount(2);

  // Not with something on top.
  await page.keyboard.press("?");
  await drag("enter", [album]);
  await expect(page.locator(".drop-hint")).toHaveCount(0);
});

test("work that was interrupted is on Home after the next start", async ({ launch, workDir }) => {
  const folder = join(workDir, "clips");
  await mkdir(folder);
  const clip = join(folder, "clip.mp4");
  await promisify(execFile)(process.env.QMO_FFMPEG || "ffmpeg", [
    "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=size=320x240:rate=30:duration=4",
    "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", clip,
  ]);
  // Many tiny ones: whatever a closed app leaves encoding ends at once.
  const clips = [clip];
  for (let copy = 1; copy < 60; copy += 1) {
    clips.push(join(folder, `clip-${copy}.mp4`));
    await cp(clip, clips[copy]);
  }
  let app = await launch("data");
  await app.openFolder(folder);
  await expect(app.page.locator("video")).toBeVisible();
  const settings = {
    video: {
      codec: "h265", crf: 24, speed_preset: "veryslow", max_height: null, max_fps: null,
      audio: "drop", audio_bitrate_kbps: 128, faststart: true, keep_metadata: true,
      hardware_acceleration: "software",
    },
    image: { format: "jpeg", quality: 82, max_edge: null, keep_metadata: false },
    output: { mode: "subfolder", name: "_optimized" },
    name_suffix: null, on_conflict: "rename", skip_if_larger: false,
    skip_if_savings_below_pct: null, concurrency: 1, preserve_timestamps: true,
  };
  await invoke(app, "start_batch_job", { paths: clips, settings });
  await app.close();

  for (const [locale, text, chip] of [
    ["en", /^Jobs: \d+% · 1 to do$/, "Work in progress"],
    ["es", /^Trabajos: \d+% · 1 por hacer$/, "Trabajo en curso"],
  ]) {
    app = await launch("data", { settings: { locale, first_run_completed: true } });
    const jobs = app.page.getByRole("button", { name: text });
    await expect(jobs).toBeVisible();
    await expect(row(app, "clips")).toContainText(chip);
    await app.capture(`job-${locale}`);
    await jobs.click();
    await expect(app.page.locator(".jobs-panel .job-item")).toHaveCount(1);
    await app.capture(`job-open-${locale}`);
    if (locale === "en") await app.close();
  }
  const [{ job_id: jobId }] = await invoke(app, "list_jobs");
  await invoke(app, "cancel_batch_job", { jobId });
  await expect
    .poll(async () => (await invoke(app, "list_jobs")).some((job) => job.running))
    .toBe(false);
});
