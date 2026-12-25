import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { chromium, test as base } from "playwright/test";

import { makeFixtures } from "../scripts/make-fixtures.mjs";
import { expectGoodLooks } from "./look.mjs";

const STARTUP_MS = 30_000;
const PORT_FILE = join("EBWebView", "DevToolsActivePort");
const OPEN_FOLDER = /^(Open folder|Abrir carpeta)$/;

/**
 * Address of the instance that owns `profile`. Chromium chooses a free port and
 * writes it there. With a port chosen here, another app could take it first,
 * and the test would quietly drive that app until its owner closed it.
 *
 * @param {string} profile
 */
async function debuggerAddress(profile) {
  const content = await readFile(join(profile, PORT_FILE), "utf8").catch(() => "");
  const [port, path] = content.split("\n");
  return path ? { port: Number(port), url: `ws://127.0.0.1:${port}${path}` } : null;
}

/** One running copy of the real binary with its own data folder. */
export class App {
  /**
   * @param {{ dataDir: string, settings?: object, env?: Record<string, string>, browserArguments?: string }} options
   * `settings` is written before the start, as settings.json.
   */
  static async launch({ dataDir, settings, env = {}, browserArguments = "" }) {
    const executable = process.env.QMO_E2E_EXE;
    if (!executable) throw new Error("QMO_E2E_EXE is not set; run the tests with pnpm test:e2e.");

    if (settings) {
      await mkdir(dataDir, { recursive: true });
      await writeFile(join(dataDir, "settings.json"), JSON.stringify(settings));
    }

    const profile = env.WEBVIEW2_USER_DATA_FOLDER || join(dataDir, "webview");
    // A previous run with the same data leaves its address behind.
    await rm(join(profile, PORT_FILE), { force: true });
    const child = spawn(executable, [], {
      env: {
        ...process.env,
        // Never inherit a profile shared with something else.
        WEBVIEW2_USER_DATA_FOLDER: "",
        ...env,
        QMO_DATA_DIR: dataDir,
        WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=0 ${browserArguments}`,
      },
      stdio: ["ignore", "ignore", "pipe"],
    });
    let stderr = "";
    child.stderr.on("data", (chunk) => (stderr += chunk));

    const app = new App(child, dataDir, profile);
    try {
      await app.#connect();
    } catch (error) {
      await app.close();
      throw new Error(`The app did not start: ${error}\nstderr:\n${stderr}`);
    }
    return app;
  }

  /** @type {import("playwright/test").Browser | undefined} */
  #browser;
  /** @type {import("playwright/test").Page} */
  page = /** @type {any} */ (undefined);
  port = 0;
  /** @type {string[]} */
  firstFrames = [];

  /**
   * @param {import("node:child_process").ChildProcess} child
   * @param {string} dataDir
   * @param {string} profile
   */
  constructor(child, dataDir, profile) {
    this.child = child;
    this.dataDir = dataDir;
    this.profile = profile;
  }

  async #connect() {
    const deadline = Date.now() + STARTUP_MS;
    for (;;) {
      if (this.child.exitCode !== null) throw new Error(`exited with ${this.child.exitCode}`);
      const address = await debuggerAddress(this.profile);
      if (address) {
        this.port = address.port;
        this.#browser = await chromium.connectOverCDP(address.url);
        break;
      }
      if (Date.now() > deadline) throw new Error(`no debugger address in ${this.profile}`);
      await new Promise((retry) => setTimeout(retry, 100));
    }
    const [context] = this.#browser.contexts();
    this.page = context.pages()[0] ?? (await context.waitForEvent("page"));
    // What is on screen until the app is ready, for the tests of the startup.
    for (;;) {
      const { text, ready } = await this.page
        .evaluate(() => ({
          text: document.body?.innerText ?? "",
          ready: !!document.querySelector(".app-shell") && !document.querySelector("#splash"),
        }))
        // The first document is still on its way.
        .catch(() => ({ text: "", ready: false }));
      if (text !== this.firstFrames.at(-1)) this.firstFrames.push(text);
      if (ready) break;
      if (Date.now() > deadline) throw new Error(`still starting: ${text}`);
    }
    // The webview drops the keys that arrive before its first frame.
    await this.page.waitForFunction(() => performance.getEntriesByType("paint").length > 0);
    await this.page.evaluate(
      () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))),
    );
  }

  /**
   * Clicks "Open folder" and answers the native dialog, which CDP cannot
   * reach. Only that one IPC reply is replaced; the rest talks to Rust.
   *
   * @param {string} folder
   */
  async openFolder(folder) {
    await this.answerFolderDialog(folder);
    await this.page.getByRole("button", { name: OPEN_FOLDER }).first().click();
  }

  /** The next native folder dialog gets this answer. @param {string} folder */
  async answerFolderDialog(folder) {
    await this.page.evaluate(answerNextDialog, { command: "pick_folder", path: folder });
  }

  /** Same, for the one that asks for a video. @param {string} video */
  async answerVideoDialog(video) {
    await this.page.evaluate(answerNextDialog, { command: "pick_video", path: video });
  }

  /**
   * Checks that everything fits and axe, at both reference sizes, and leaves
   * the pictures for a person to look at. Only when QMO_E2E_SCREENSHOTS names a
   * folder, or in the tests that are about it.
   *
   * @param {string} name
   * @param {() => Promise<unknown>} [prepare] runs at each size, for what a
   * change of size closes.
   * @param {boolean} [always]
   */
  async capture(name, prepare, always = false) {
    const dir = process.env.QMO_E2E_SCREENSHOTS;
    if (!dir && !always) return;
    for (const [width, height] of [[900, 600], [1320, 900]]) {
      await this.page.setViewportSize({ width, height });
      await prepare?.();
      if (dir) await this.page.screenshot({ path: join(dir, `${name}-${width}.png`) });
      await expectGoodLooks(this.page, `${name}-${width}`);
    }
  }

  async settings() {
    return JSON.parse(await readFile(join(this.dataDir, "settings.json"), "utf8"));
  }

  async close() {
    await this.#browser?.close().catch(() => {});
    if (this.child.exitCode === null && this.child.signalCode === null) {
      const exited = once(this.child, "exit");
      this.child.kill();
      await exited;
    }
  }
}

/** @param {App} app @param {string} command @param {object} [args] */
export function invoke(app, command, args = {}) {
  return app.page.evaluate(
    ([name, payload]) => /** @type {any} */ (window).__TAURI_INTERNALS__.invoke(name, payload),
    /** @type {const} */ ([command, args]),
  );
}

/**
 * Writes the list of folders before the start. The first one was opened last.
 *
 * @param {string} dataDir
 * @param {(string | ({ path: string } & Record<string, unknown>))[]} folders
 */
export async function registerFolders(dataDir, folders) {
  await mkdir(dataDir, { recursive: true });
  const workspaces = folders.map((folder, index) => {
    const entry = typeof folder === "string" ? { path: folder } : folder;
    return {
      id: `e2e-${index}`,
      name: basename(entry.path),
      last_opened_at: new Date(Date.now() - (index * 26 + 1) * 3_600_000).toISOString(),
      ...entry,
    };
  });
  const registry = { schema_version: 1, workspaces };
  await writeFile(join(dataDir, "workspaces.json"), JSON.stringify(registry));
}

/**
 * Runs in the page. The app's CSP makes Tauri use its postMessage channel, so
 * that is where the request is caught.
 *
 * @param {{ command: string, path: string }} answer
 */
function answerNextDialog({ command, path }) {
  const { chrome, __TAURI_INTERNALS__: tauri } = /** @type {any} */ (window);
  const webview = chrome.webview;
  const send = webview.postMessage;
  webview.postMessage = (/** @type {unknown} */ message) => {
    const request = typeof message === "string" ? JSON.parse(message) : null;
    if (request?.cmd !== command) return send.call(webview, message);
    webview.postMessage = send;
    tauri.runCallback(request.callback, path);
  };
}

/**
 * - `workDir`: temporary folder, removed after the test.
 * - `album`: a small generated album inside it.
 * - `launch`: starts an instance that is closed after the test.
 *
 * @type {import("playwright/test").TestType<any, any>}
 */
export const test = base.extend({
  workDir: async ({}, use) => {
    const dir = await mkdtemp(join(tmpdir(), "qmo-e2e-"));
    await use(dir);
    // WebView2 child processes release the profile shortly after the app exits.
    await rm(dir, { recursive: true, force: true, maxRetries: 20, retryDelay: 250 });
  },
  album: async ({ workDir }, use) => {
    const { album } = await makeFixtures({ out: join(workDir, "media"), images: 5, clips: false });
    await use(album);
  },
  launch: async ({ workDir }, use) => {
    /** @type {App[]} */
    const apps = [];
    await use(async (/** @type {string} */ name, options = {}) => {
      const app = await App.launch({
        dataDir: join(workDir, name),
        settings: { locale: "en", first_run_completed: true },
        ...options,
      });
      apps.push(app);
      return app;
    });
    await Promise.all(apps.map((app) => app.close()));
  },
});
