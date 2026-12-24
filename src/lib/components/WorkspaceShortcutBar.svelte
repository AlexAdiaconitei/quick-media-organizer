<script lang="ts">
  import ShortcutBar from "./ShortcutBar.svelte";
  import { modLabel, skipModLabel } from "../shortcuts";
  import { getApp } from "../state/app.svelte";

  let { vertical }: { vertical: boolean } = $props();

  const app = getApp();
  const { folderPicker, notices, preferences, workspace } = app;

  /// Lights up the key the button stands for, then runs its action.
  function flash(label: string, action: () => unknown) {
    return () => {
      notices.flashKey(label);
      void action();
    };
  }
</script>

<ShortcutBar
  locale={preferences.locale}
  progressCurrent={workspace.progress.current}
  progressTotal={workspace.progress.total}
  activeKey={notices.activeKey}
  {vertical}
  pendingTrim={workspace.pendingTrim}
  disabled={app.workspaceDisabled}
  chromeDisabled={app.chromeDisabled}
  onSave={flash("Enter", workspace.save)}
  onFolder={folderPicker.show}
  onDelete={flash(modLabel("D"), workspace.trash)}
  onSkip={flash(skipModLabel(), () => workspace.skip(1))}
  onPrev={flash("ArrowLeft", () => workspace.skip(-1))}
  onNext={flash("ArrowRight", () => workspace.skip(1))}
  onUndo={flash("Undo", workspace.undo)}
  onInfo={() => app.toggleMetadata()}
  onOptions={app.openOptions}
  onHelp={app.openHelp}
/>
