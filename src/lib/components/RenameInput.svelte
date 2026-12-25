<script lang="ts">
  import Icon from "./Icon.svelte";
  import { format, t, type Locale } from "../i18n";
  import { modLabel } from "../shortcuts";

  /// The name, where the file goes, and the button that does both.
  let {
    locale,
    value = $bindable(""),
    armedFolder = null,
    inputRef = $bindable<HTMLInputElement | null>(null),
    extension = "",
    pendingTrim = false,
    disabled = false,
    onSave,
    onFolder,
    onLeaveFolder,
  }: {
    locale: Locale;
    value?: string;
    armedFolder?: string | null;
    inputRef?: HTMLInputElement | null;
    /// It stays, so it is shown and not typed.
    extension?: string;
    pendingTrim?: boolean;
    disabled?: boolean;
    onSave: () => void;
    onFolder: () => void;
    onLeaveFolder: () => void;
  } = $props();

  const uid = $props.id();
  /// The same ones as in `rename.rs`, which leaves them out.
  const invalid = $derived([...new Set(value.match(/[/\\:*?"<>|]/g))].join(" "));
  const hint = $derived.by(() => {
    if (invalid) return format(locale, "nameInvalid", { characters: invalid });
    if (value.trim()) return t(locale, "nameReady");
    return t(locale, armedFolder ? "nameKept" : "nameEmpty");
  });
  const action = $derived.by(() => {
    if (pendingTrim) return "shortcuts.enterTrimSave";
    return armedFolder ? "folderPicker.title" : "sidePanel.tabRename";
  });
</script>

<div class="rename-row">
  <label class="field-label" for="rename-input">{t(locale, "nameLabel")}</label>
  <div class="rename-input-wrap">
    <input
      id="rename-input"
      class="rename-input"
      type="text"
      bind:this={inputRef}
      bind:value
      placeholder={t(locale, "namePlaceholder")}
      aria-describedby="{uid}-hint"
      autocomplete="off"
      spellcheck="false"
    />
    {#if extension}<span class="rename-extension">.{extension}</span>{/if}
  </div>
  <p class={["rename-hint", { invalid }]} id="{uid}-hint">
    {#if invalid}<Icon name="alert" size={16} />{/if}
    {hint}
  </p>

  <div class="destination">
    {#key armedFolder}
      <button
        type="button"
        class={["ghost-btn destination-btn", { armed: armedFolder }]}
        title={armedFolder ?? t(locale, "changeFolder")}
        {disabled}
        onclick={onFolder}
      >
        <Icon name={armedFolder ? "folderOpen" : "folder"} />
        <span class="destination-path">{armedFolder ?? t(locale, "sameFolder")}</span>
        <span class="key" aria-hidden="true">{modLabel("F")}</span>
      </button>
    {/key}
    {#if armedFolder}
      <button
        type="button"
        class="icon-btn"
        aria-label={t(locale, "leaveFolder")}
        title="{t(locale, 'leaveFolder')} (Esc)"
        onclick={onLeaveFolder}
      >
        <Icon name="close" />
      </button>
    {/if}
  </div>

  <button
    type="button"
    class="primary-btn save-btn"
    disabled={disabled || (!armedFolder && !value.trim())}
    onclick={onSave}
  >
    <Icon name="check" />
    {t(locale, action)}
    <span class="key" aria-hidden="true">Enter</span>
  </button>
</div>
