import {
  buildScreenshotBatchItems,
  buildScreenshotBatchJob,
  buildScreenshotStorage,
  buildScreenshotVideoWorkspaceState,
  buildScreenshotWorkspaceState,
  type ScreenshotMode,
} from "../screenshotDemo";
import type { App } from "./app.svelte";

/// Puts the app in one of the canned states `pnpm capture-screenshots` shoots.
/// Preferences are never saved from here: nothing calls `startSaving`.
export function applyScreenshotDemo(app: App, mode: ScreenshotMode) {
  const { batch, jobs, preferences, workspace } = app;
  if (mode === "welcome") {
    preferences.showWelcome = true;
    return;
  }

  if (mode.startsWith("batch-")) {
    workspace.data = buildScreenshotWorkspaceState();
    batch.use(buildScreenshotBatchItems());
    if (mode === "batch-progress" || mode === "batch-done") {
      jobs.list = [buildScreenshotBatchJob(mode === "batch-done")];
    }
    if (mode === "batch-settings") {
      batch.showEstimate({
        bytes_before: 1_224_802_304,
        estimated_bytes_after: 438_304_768,
        sampled_files: 8,
        total_files: 12,
        failed_samples: 0,
      });
    }
    batch.open = true;
    return;
  }

  if (mode.startsWith("options-")) {
    workspace.data = buildScreenshotWorkspaceState();
    app.storedFiles.overview = buildScreenshotStorage(mode === "options-storage");
    app.storedFiles.expanded = true;
    app.showOptions = true;
    return;
  }

  const video = mode === "workspace-video";
  workspace.renameValue = video ? "Day at the park" : "Sunset at the beach";
  workspace.data = video ? buildScreenshotVideoWorkspaceState() : buildScreenshotWorkspaceState();
}
