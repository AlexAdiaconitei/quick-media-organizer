<script lang="ts">
  import { t, type Locale } from "../i18n";
  import type { Sound } from "../state/sound.svelte";
  import Icon from "./Icon.svelte";

  let {
    locale,
    sound,
    disabled = false,
    onDone,
  }: {
    locale: Locale;
    sound: Sound;
    /// The video has no sound.
    disabled?: boolean;
    /// The pointer is done with it: the keyboard can go back to where it was.
    onDone?: () => void;
  } = $props();

  const on = $derived(sound.on && !disabled);
  const level = $derived(on ? sound.volume : 0);
  const label = $derived(t(locale, on ? "player.mute" : "player.unmute"));
</script>

<div class="volume">
  <button
    type="button"
    class="tool"
    {disabled}
    title={disabled ? t(locale, "player.noSound") : `${label} (M)`}
    aria-label={label}
    onclick={(event) => {
      sound.toggle();
      // Zero when it was pressed with the keyboard.
      if (event.detail > 0) onDone?.();
    }}
  >
    <span class={["swap", { on }]}><Icon name="mute" /><Icon name="sound" /></span>
  </button>
  <input
    type="range"
    class="filled"
    min="0"
    max="1"
    step="0.05"
    {disabled}
    value={level}
    style:--at={level}
    aria-label={t(locale, "player.volume")}
    aria-valuetext="{Math.round(level * 100)}%"
    oninput={(event) => sound.setVolume(event.currentTarget.valueAsNumber)}
    onpointerup={onDone}
    onkeydowncapture={(event) => {
      // Beyond it these move the video, or go to another file. As a capture,
      // because Svelte handles a plain one after the listeners of the player.
      if (/^(Arrow|Page|Home|End)/.test(event.key)) event.stopPropagation();
    }}
  />
</div>

<style>
  .volume {
    display: flex;
    flex: none;
    align-items: center;
    gap: 8px;
  }

  .volume input {
    width: 72px;
  }
</style>
