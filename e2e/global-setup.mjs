import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { join } from "node:path";

/** Hash of the installed app's settings. Read only: no test may change them. */
async function realSettingsHash() {
  const { APPDATA } = process.env;
  if (!APPDATA) throw new Error("APPDATA is not set.");
  const conf = JSON.parse(
    await readFile(new URL("../src-tauri/tauri.conf.json", import.meta.url), "utf8"),
  );
  const content = await readFile(join(APPDATA, conf.identifier, "settings.json")).catch((error) => {
    if (error.code === "ENOENT") return null;
    throw error;
  });
  return content && createHash("sha256").update(content).digest("hex");
}

export default async function globalSetup() {
  const before = await realSettingsHash();
  return async () => {
    const after = await realSettingsHash();
    if (after !== before) {
      throw new Error(
        `The real settings.json changed during the tests (${before} -> ${after}). ` +
          "Either isolation is broken or the installed app was in use.",
      );
    }
    console.log(`Real settings.json unchanged (sha256 ${after ?? "none, file absent"}).`);
  };
}
