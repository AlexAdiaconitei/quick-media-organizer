import { execFileSync } from "node:child_process";
import { once } from "node:events";
import { mkdir, readdir, readFile, rename, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { expect } from "playwright/test";

import { test } from "./app.mjs";

/** Asks the window to close, as its X button does. @param {any} app */
async function closeWindow(app) {
  const exited = once(app.child, "exit");
  execFileSync("taskkill", ["/PID", String(app.child.pid)]);
  await exited;
}

/** @param {any} app @param {string} command @param {object} [args] */
function invoke(app, command, args = {}) {
  return app.page.evaluate(
    ([name, payload]) => /** @type {any} */ (window).__TAURI_INTERNALS__.invoke(name, payload),
    [command, args],
  );
}

test("closing right after skipping keeps the position and the album clean", async ({
  album,
  launch,
}) => {
  const before = await readdir(album);
  let app = await launch("data");
  await app.openFolder(album);
  await expect(app.page.locator("img.preview-media")).toBeVisible();
  const { state } = await invoke(app, "get_bootstrap");
  expect(state.current_index).toBe(0);
  await invoke(app, "skip_current", { delta: 1 });
  await invoke(app, "skip_current", { delta: 1 });
  // Well within the time skips are grouped for.
  await closeWindow(app);

  expect(await readdir(album)).toEqual(before);
  app = await launch("data", { settings: undefined });
  await expect.poll(async () => (await invoke(app, "get_state")).current_index).toBe(2);
});

test("a moved album is located and its history still works", async ({ album, launch, workDir }) => {
  const app = await launch("data");
  await app.openFolder(album);
  await expect(app.page.locator("img.preview-media")).toBeVisible();
  const before = (await readdir(album)).sort();
  await invoke(app, "trash_current");
  const [{ id }] = await invoke(app, "list_workspaces");
  await invoke(app, "close_workspace");

  const moved = join(workDir, "moved");
  // The preview may still hold a file for a moment.
  await expect(() => rename(album, moved)).toPass();
  await expect(invoke(app, "open_workspace", { id })).rejects.toThrow("storage.unavailable");
  expect((await invoke(app, "list_workspaces"))[0].availability).toBe("unavailable");

  await invoke(app, "relocate_workspace", { id, path: moved });
  expect((await invoke(app, "open_workspace", { id })).stats.trashed).toBe(1);
  await invoke(app, "undo_last");
  const after = (await readdir(moved)).filter((name) => name !== "_deleted").sort();
  expect(after).toEqual(before);
});

test("a folder that is gone and a damaged file are explained in the user's language", async ({
  launch,
  workDir,
}) => {
  const data = join(workDir, "data");
  await mkdir(data, { recursive: true });
  await writeFile(join(data, "workspaces.json"), "{ half");
  for (const [locale, unavailable, damaged] of [
    ["en", "This folder is not available", "The list of folders was damaged"],
    ["es", "Esta carpeta no está disponible", "La lista de carpetas estaba dañada"],
  ]) {
    await writeFile(join(data, "workspaces.json"), "{ half");
    const settings = { locale, first_run_completed: true };
    const app = await launch("data", { settings });
    const toast = app.page.locator(".toast.error");
    await expect(toast).toContainText(damaged);
    for (const [width, height] of [
      [900, 600],
      [1320, 900],
    ]) {
      await app.page.setViewportSize({ width, height });
      await capture(app, `damaged-${locale}-${width}`);
    }
    await app.openFolder(join(workDir, "missing"));
    await expect(toast).toContainText(unavailable);
    for (const [width, height] of [
      [900, 600],
      [1320, 900],
    ]) {
      await app.page.setViewportSize({ width, height });
      await app.openFolder(join(workDir, "missing"));
      await expect(toast).toContainText(unavailable);
      await capture(app, `unavailable-${locale}-${width}`);
    }
    await app.close();
  }
  const kept = (await readdir(data)).filter((name) => name.startsWith("workspaces.json.corrupt"));
  expect(kept).toHaveLength(2);
  expect(await readFile(join(data, kept[0]), "utf8")).toBe("{ half");
  await rm(join(data, kept[0]));
});

/** Only when someone wants to look at them. @param {any} app @param {string} name */
async function capture(app, name) {
  const dir = process.env.QMO_E2E_SCREENSHOTS;
  if (dir) await app.page.screenshot({ path: join(dir, `${name}.png`) });
}
