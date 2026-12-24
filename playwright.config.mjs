import { defineConfig } from "playwright/test";

/** Drives the real desktop binary; start it with `pnpm test:e2e`. */
export default defineConfig({
  testDir: "e2e",
  testMatch: "**/*.e2e.mjs",
  globalSetup: "./e2e/global-setup.mjs",
  outputDir: "test-results",
  // Every test opens at least one native window.
  workers: 1,
  // Generous: on a machine that is also compiling, starting the app can take long.
  timeout: 120_000,
  // Commands share the main thread with ffmpeg probing, so replies can lag.
  expect: { timeout: 15_000 },
  forbidOnly: !!process.env.CI,
  reporter: "list",
});
