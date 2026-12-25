<script lang="ts">
  import Icon from "./Icon.svelte";
  import Kbd from "./Kbd.svelte";
  import { t, type Locale } from "../i18n";
  import type { ShortcutAction, ShortcutEntry } from "../keyboard/reference";

  let {
    locale,
    shortcuts,
    open = $bindable(true),
    actions,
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
    activeKey?: ShortcutAction | null;
    disabled?: boolean;
    chromeDisabled?: boolean;
    vertical?: boolean;
    pendingTrim?: boolean;
  } = $props();

  /// These do not touch the current file, so a running job does not block them.
  const CHROME: ShortcutAction[] = ["folder", "help", "cancel"];
  const uid = $props.id();
  const STEPS = [
    { action: "previous", icon: "left", label: "shortcuts.prev" },
    { action: "next", icon: "right", label: "shortcuts.next" },
  ] as const;
</script>

<div class="shortcut-bar" class:shortcut-bar-vertical={vertical}>
  <div class="shortcut-head">
    <button
      type="button"
      class="fold shortcut-toggle"
      aria-expanded={open}
      aria-controls={uid}
      onclick={() => (open = !open)}
    >
      <Icon name="right" size={16} />
      {t(locale, "shortcuts.title")}
    </button>
    {#each STEPS as { action, icon, label } (action)}
      <button
        type="button"
        class="icon-btn small"
        aria-label={t(locale, label)}
        title={t(locale, label)}
        {disabled}
        onclick={actions[action]}
      >
        <Icon name={icon} />
      </button>
    {/each}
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
