import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium, test as base } from "playwright/test";

import { makeFixtures } from "../scripts/make-fixtures.mjs";

const STARTUP_MS = 30_000;
const OPEN_FOLDER = /^(Open folder|Abrir carpeta)$/;

/** Ports of the instances this process has open. @type {Set<number>} */
const portsInUse = new Set();

/** @param {number} port 0 lets the system choose. */
async function freePort(port) {
  const server = createServer();
  try {
    server.listen(port, "127.0.0.1");
    await once(server, "listening");
    return /** @type {import("node:net").AddressInfo} */ (server.address()).port;
  } catch {
    return null;
  } finally {
    server.close();
  }
}

/**
 * QMO_CDP_PORT is the first port to try, for machines where several people or
 * agents share the ports; otherwise the system picks a free one.
 */
async function reservePort() {
  let candidate = Number(process.env.QMO_CDP_PORT) || 0;
  for (;;) {
    if (!portsInUse.has(candidate)) {
      // Reserved before awaiting: two instances may start at the same time.
      if (candidate) portsInUse.add(candidate);
      const port = await freePort(candidate);
      if (port) {
        portsInUse.add(port);
        return port;
      }
      portsInUse.delete(candidate);
    }
    if (candidate) candidate += 1;
  }
}

/** One running copy of the real binary with its own data folder. */
export class App {
  /**
   * @param {{ dataDir: string, settings?: object, env?: Record<string, string> }} options
   * `settings` is written before the start, as settings.json.
   */
  static async launch({ dataDir, settings, env = {} }) {
    const executable = process.env.QMO_E2E_EXE;
    if (!executable) throw new Error("QMO_E2E_EXE is not set; run the tests with pnpm test:e2e.");

    if (settings) {
      await mkdir(dataDir, { recursive: true });
      await writeFile(join(dataDir, "settings.json"), JSON.stringify(settings));
    }

    const port = await reservePort();
    const child = spawn(executable, [], {
      env: {
        ...process.env,
        // Never inherit a profile shared with something else.
        WEBVIEW2_USER_DATA_FOLDER: "",
        ...env,
        QMO_DATA_DIR: dataDir,
        WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`,
      },
      stdio: ["ignore", "ignore", "pipe"],
    });
    let stderr = "";
    child.stderr.on("data", (chunk) => (stderr += chunk));

    const app = new App(child, dataDir, port);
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

  /**
   * @param {import("node:child_process").ChildProcess} child
   * @param {string} dataDir
   * @param {number} port
   */
  constructor(child, dataDir, port) {
    this.child = child;
    this.dataDir = dataDir;
    this.port = port;
  }

  async #connect() {
    const deadline = Date.now() + STARTUP_MS;
    for (;;) {
      if (this.child.exitCode !== null) throw new Error(`exited with ${this.child.exitCode}`);
      try {
        this.#browser = await chromium.connectOverCDP(`http://127.0.0.1:${this.port}`);
        break;
      } catch (error) {
        if (Date.now() > deadline) throw error;
        await new Promise((retry) => setTimeout(retry, 100));
      }
    }
    const [context] = this.#browser.contexts();
    this.page = context.pages()[0] ?? (await context.waitForEvent("page"));
    await this.page.getByRole("button", { name: OPEN_FOLDER }).first().waitFor();

    // The page draws the welcome screen until Rust answers with the settings.
    // Acting before that races with the app's own startup, and the answer can
    // take seconds because probing ffmpeg blocks the main thread.
    const stored = await this.settings().catch(() => null);
    if (stored?.first_run_completed) {
      await this.page
        .locator(".welcome-screen")
        .waitFor({ state: "detached", timeout: STARTUP_MS });
    }
  }

  /**
   * Clicks "Open folder" and answers the native dialog, which CDP cannot
   * reach. Only that one IPC reply is replaced; the rest talks to Rust.
   *
   * @param {string} folder
   */
  async openFolder(folder) {
    await this.page.evaluate(answerNextFolderDialog, folder);
    await this.page.getByRole("button", { name: OPEN_FOLDER }).first().click();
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
    portsInUse.delete(this.port);
  }
}

/**
 * Runs in the page. The app's CSP makes Tauri use its postMessage channel, so
 * that is where the request is caught.
 *
 * @param {string} folder
 */
function answerNextFolderDialog(folder) {
  const { chrome, __TAURI_INTERNALS__: tauri } = /** @type {any} */ (window);
  const webview = chrome.webview;
  const send = webview.postMessage;
  webview.postMessage = (/** @type {unknown} */ message) => {
    const request = typeof message === "string" ? JSON.parse(message) : null;
    if (request?.cmd !== "pick_folder") return send.call(webview, message);
    webview.postMessage = send;
    tauri.runCallback(request.callback, folder);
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
