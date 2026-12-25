<script lang="ts">
  import ShortcutBar from "./ShortcutBar.svelte";
  import { shortcutActions } from "../keyboard/actions";
  import { barShortcuts } from "../keyboard/reference";
  import { getApp } from "../state/app.svelte";

  let { vertical }: { vertical: boolean } = $props();

  const app = getApp();
  const { notices, preferences, workspace } = app;
  const actions = shortcutActions(app);

  const shortcuts = $derived(
    barShortcuts(preferences.locale, {
      video: !!workspace.data.item?.is_video,
      armed: !!workspace.data.armed_folder,
      first: workspace.data.current_index === 0,
    }),
  );
</script>

<ShortcutBar
  locale={preferences.locale}
  {shortcuts}
  bind:open={preferences.showShortcuts}
  {actions}
  progressCurrent={workspace.progress.current}
  progressTotal={workspace.progress.total}
  activeKey={notices.activeKey}
  {vertical}
  pendingTrim={workspace.pendingTrim}
  disabled={app.workspaceDisabled}
  chromeDisabled={app.chromeDisabled}
/>
