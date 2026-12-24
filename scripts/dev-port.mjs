const DEFAULT_DEV_PORT = 1420;

/**
 * Port of the Vite dev server. `QMO_DEV_PORT` lets several checkouts run at
 * once; Vite, `devUrl` and the screenshot script all read it from here.
 *
 * The port above it is reserved too: Vite uses it for HMR when developing
 * against another device.
 *
 * @param {Record<string, string | undefined>} env
 * @returns {number}
 */
export function devPort(env) {
  const raw = env.QMO_DEV_PORT?.trim();
  if (!raw) return DEFAULT_DEV_PORT;
  const port = Number(raw);
  if (!/^\d+$/.test(raw) || port < 1024 || port > 65534) {
    throw new Error(`QMO_DEV_PORT must be a port between 1024 and 65534, got "${raw}".`);
  }
  return port;
}

/**
 * Arguments for `tauri dev`. Without `QMO_DEV_PORT` they are exactly what the
 * caller passed, so the default run keeps using tauri.conf.json untouched.
 *
 * @param {Record<string, string | undefined>} env
 * @param {string[]} extraArgs
 * @returns {string[]}
 */
export function tauriDevArgs(env, extraArgs) {
  const port = devPort(env);
  if (port === DEFAULT_DEV_PORT) return ["dev", ...extraArgs];
  const config = JSON.stringify({ build: { devUrl: `http://localhost:${port}` } });
  return ["dev", "--config", config, ...extraArgs];
}
