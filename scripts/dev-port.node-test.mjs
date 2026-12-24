import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";

import { devPort, tauriDevArgs } from "./dev-port.mjs";

test("without QMO_DEV_PORT nothing changes", async () => {
  const conf = JSON.parse(
    await readFile(new URL("../src-tauri/tauri.conf.json", import.meta.url), "utf8"),
  );
  assert.equal(conf.build.devUrl, `http://localhost:${devPort({})}`);
  assert.equal(devPort({ QMO_DEV_PORT: "" }), devPort({}));
  assert.deepEqual(tauriDevArgs({}, ["--release"]), ["dev", "--release"]);
});

test("QMO_DEV_PORT reaches both Vite and devUrl", () => {
  const env = { QMO_DEV_PORT: "1431" };
  assert.equal(devPort(env), 1431);
  const args = tauriDevArgs(env, ["--no-watch"]);
  assert.deepEqual([args[0], args[1], args[3]], ["dev", "--config", "--no-watch"]);
  assert.deepEqual(JSON.parse(args[2]), { build: { devUrl: "http://localhost:1431" } });
});

test("an unusable port is rejected instead of ignored", () => {
  for (const value of ["abc", "80", "70000", "14.5", "-1"]) {
    assert.throws(() => devPort({ QMO_DEV_PORT: value }), /QMO_DEV_PORT/);
  }
});
