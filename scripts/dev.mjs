#!/usr/bin/env node
/** `pnpm dev`: the desktop app in development, on `QMO_DEV_PORT` if it is set. */
import { tauriDevArgs } from "./dev-port.mjs";
import { runTauri } from "./tauri-cli.mjs";

process.exitCode = await runTauri(tauriDevArgs(process.env, process.argv.slice(2)));
