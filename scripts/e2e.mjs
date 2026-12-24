#!/usr/bin/env node
/**
 * End-to-end tests against the real desktop binary (Windows only).
 *
 *   pnpm test:e2e [playwright arguments]
 *
 * Builds a debug binary with the frontend embedded, so no dev server is
 * involved. Set QMO_E2E_EXE to test an existing binary instead.
 */
import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { createRequire } from "node:module";
import { join, resolve } from "node:path";

import { runTauri } from "./tauri-cli.mjs";

const ROOT = join(import.meta.dirname, "..");
const TARGET = process.env.CARGO_TARGET_DIR ?? join(ROOT, "src-tauri", "target");

if (process.platform !== "win32") {
  throw new Error("The e2e tests drive WebView2 and only run on Windows.");
}

let executable = process.env.QMO_E2E_EXE;
if (!executable) {
  const code = await runTauri(["build", "--debug", "--no-bundle"]);
  if (code !== 0) process.exit(code);
  executable = join(TARGET, "debug", "quick-media-organizer.exe");
}
if (!existsSync(executable)) throw new Error(`There is no binary at ${executable}.`);

const cli = createRequire(import.meta.url).resolve("playwright/package.json");
const { status } = spawnSync(
  process.execPath,
  [join(cli, "..", "cli.js"), "test", ...process.argv.slice(2)],
  { cwd: ROOT, stdio: "inherit", env: { ...process.env, QMO_E2E_EXE: resolve(executable) } },
);
process.exitCode = status ?? 1;
