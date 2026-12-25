<script lang="ts">
  import Kbd from "./Kbd.svelte";
  import { format, t, type Locale } from "../i18n";
  import type { ShortcutAction, ShortcutEntry } from "../keyboard/reference";

  let {
    locale,
    shortcuts,
    open = $bindable(true),
    actions,
    progressCurrent,
    progressTotal,
    activeKey = null,
    disabled = false,
    chromeDisabled = false,
    vertical = false,
    pendingTrim = false,
  }: {
    locale: Locale;
    shortcuts: ShortcutEntry[];
    open?: boolean;
    actions: Record<ShortcutAction, () => void>;
    progressCurrent: number;
    progressTotal: number;
    activeKey?: ShortcutAction | null;
    disabled?: boolean;
    chromeDisabled?: boolean;
    vertical?: boolean;
    pendingTrim?: boolean;
  } = $props();

  /// These do not touch the current file, so a running job does not block them.
  const CHROME: ShortcutAction[] = ["folder", "help", "cancel"];
  const uid = $props.id();
</script>

<div class="shortcut-bar" class:shortcut-bar-vertical={vertical}>
  <div class="shortcut-head">
    <button
      type="button"
      class="shortcut-toggle"
      aria-expanded={open}
      aria-controls={uid}
      onclick={() => (open = !open)}
    >
      <span class="shortcut-chevron" aria-hidden="true"></span>
      {t(locale, "shortcuts.title")}
    </button>
    <span class="shortcut-progress">
      {format(locale, "progress", {
        current: progressTotal === 0 ? 0 : progressCurrent,
        total: progressTotal,
      })}
    </span>
  </div>
  <div class="shortcut-row" id={uid} hidden={!open}>
    {#each shortcuts as { action, keys, text } (action)}
      <Kbd
        label={keys}
        text={action === "save" && pendingTrim ? t(locale, "shortcuts.enterTrimSave") : text}
        danger={action === "trash"}
        active={activeKey === action}
        disabled={CHROME.includes(action) ? chromeDisabled : disabled}
        onclick={actions[action]}
      />
    {/each}
  </div>
</div>
