import { spawn } from "node:child_process";
import { createRequire } from "node:module";

/**
 * Runs the Tauri CLI through node rather than the `tauri` shim: on Windows the
 * shim needs a shell, which would mangle JSON passed to `--config`.
 *
 * @param {string[]} args
 * @returns {Promise<number>} exit code
 */
export function runTauri(args) {
  const cli = createRequire(import.meta.url).resolve("@tauri-apps/cli/tauri.js");
  const child = spawn(process.execPath, [cli, ...args], { stdio: "inherit" });
  // Ctrl+C reaches the whole console group; let the CLI shut its children down
  // before this process goes away.
  process.on("SIGINT", () => {});
  process.on("SIGTERM", () => child.kill("SIGTERM"));
  return new Promise((resolveExit, rejectExit) => {
    child.once("error", rejectExit);
    child.once("exit", (code) => resolveExit(code ?? 1));
  });
}
