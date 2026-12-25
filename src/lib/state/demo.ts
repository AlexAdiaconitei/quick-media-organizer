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
  const { jobs, preferences, workspace } = app;
  if (mode === "welcome") {
    preferences.showWelcome = true;
    return;
  }

  if (mode.startsWith("batch-")) {
    workspace.data = buildScreenshotWorkspaceState();
    jobs.items = buildScreenshotBatchItems();
    if (mode === "batch-progress" || mode === "batch-done") {
      jobs.list = [buildScreenshotBatchJob(mode === "batch-done")];
    }
    jobs.demoStep = mode === "batch-settings" ? "settings" : null;
    jobs.panelOpen = true;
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
