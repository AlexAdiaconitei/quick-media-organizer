import { builtInPresets, defaultBatchSettings, matchingPreset } from "../batch";
import type { BatchJobStatus, BatchSettings, MediaItem } from "../types";

/// The batch panel and the job it runs, as the rest of the app sees them.
export class Jobs {
  panelOpen = $state(false);
  running = $state(false);
  /// Files handed to the panel; null means "use the open queue".
  items = $state<MediaItem[] | null>(null);
  autoStart = $state(false);
  /// Settings for the quick picker in the Optimize tab, handed to the batch
  /// panel when the user runs it or opens the advanced view.
  quickSettings = $state<BatchSettings>(defaultBatchSettings());
  /// Preset ids do not depend on the language, only their names do.
  readonly quickPresetId = $derived(
    matchingPreset(builtInPresets("en"), this.quickSettings)?.id ?? null,
  );
  /// Screenshot mode only.
  demoJob = $state<BatchJobStatus | null>(null);
  demoStep = $state<"select" | "settings" | "run" | null>(null);

  openPanel = () => {
    this.items = null;
    this.autoStart = false;
    this.panelOpen = true;
  };

  /// "Advanced options" hands the current file and the quick settings over to
  /// the full panel.
  openFor(item: MediaItem | null | undefined, autoStart = false) {
    if (!item) return;
    this.items = [item];
    this.autoStart = autoStart;
    this.panelOpen = true;
  }

  closePanel() {
    this.panelOpen = false;
    this.items = null;
    this.autoStart = false;
  }
}
