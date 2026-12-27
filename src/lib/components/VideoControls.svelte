<script lang="ts">
  /// The controls of a video under review, below its picture. They follow the
  /// element, whoever else moves it.
  import { formatShort } from "../editor/time";
  import { t, type Locale } from "../i18n";
  import type { Sound } from "../state/sound.svelte";
  import Icon from "./Icon.svelte";
  import VolumeControl from "./VolumeControl.svelte";

  let {
    locale,
    video,
    player,
    sound,
  }: {
    locale: Locale;
    video: HTMLVideoElement;
    /// What fills the screen.
    player: HTMLElement;
    sound: Sound;
  } = $props();

  const RATES = [1, 1.5, 2, 0.5];
  const STEP_SECONDS = 10;

  let time = $state(0);
  let duration = $state(0);
  let paused = $state(true);
  let rate = $state(1);
  let full = $state(false);

  const playLabel = $derived(t(locale, paused ? "timeline.play" : "timeline.pause"));
  const fullLabel = $derived(t(locale, full ? "player.exitFull" : "player.full"));
  const shownRate = $derived(`${new Intl.NumberFormat(locale).format(rate)}×`);

  function follow() {
    time = video.currentTime;
    duration = Number.isFinite(video.duration) ? video.duration : 0;
    paused = video.paused;
    rate = video.playbackRate;
  }

  $effect(() => {
    const listeners = new AbortController();
    const { signal } = listeners;
    for (const event of [
      "loadedmetadata", "durationchange", "timeupdate", "seeking", "play", "pause", "ended", "ratechange", "emptied",
    ]) {
      video.addEventListener(event, follow, { signal });
    }
    // Clicking the picture is the quickest way to stop it.
    video.addEventListener("click", togglePlay, { signal });
    video.addEventListener("dblclick", toggleFull, { signal });
    player.addEventListener("keydown", handleKey, { signal });
    document.addEventListener("fullscreenchange", () => (full = document.fullscreenElement === player), { signal });
    follow();
    return () => listeners.abort();
  });

  /// The element only says where it is four times a second.
  $effect(() => {
    if (paused) return;
    let frame = requestAnimationFrame(function next() {
      time = video.currentTime;
      frame = requestAnimationFrame(next);
    });
    return () => cancelAnimationFrame(frame);
  });

  function togglePlay() {
    // Interrupted by another file, or by a pause: nothing to tell.
    if (video.paused) video.play().catch(() => {});
    else video.pause();
  }

  function seek(seconds: number) {
    if (duration > 0) video.currentTime = Math.min(duration, Math.max(0, seconds));
  }

  function nextRate() {
    video.playbackRate = RATES[(RATES.indexOf(video.playbackRate) + 1) % RATES.length];
  }

  function toggleFull() {
    const change = document.fullscreenElement ? document.exitFullscreen() : player.requestFullscreen();
    // Refused by the system: it stays as it is.
    change.catch(() => {});
  }

  /// With the focus on the picture or on its controls. The rest of the keys
  /// are for the file.
  function handleKey(event: KeyboardEvent) {
    // In full screen the file is all there is: its name, the questions and the
    // notices would not be seen.
    if (full) event.stopPropagation();
    if (event.ctrlKey || event.metaKey || event.altKey || event.shiftKey) return;
    const onButton = event.target instanceof HTMLButtonElement;
    const actions: Record<string, (() => void) | false> = {
      " ": !onButton && togglePlay,
      ArrowLeft: () => seek(video.currentTime - STEP_SECONDS),
      ArrowRight: () => seek(video.currentTime + STEP_SECONDS),
      Home: () => seek(0),
      End: () => seek(duration),
      m: sound.toggle,
      f: toggleFull,
    };
    const action = actions[event.key.length === 1 ? event.key.toLowerCase() : event.key];
    if (!action) return;
    event.preventDefault();
    if (!event.repeat || event.key.startsWith("Arrow")) action();
  }

  /// After the pointer, its keys and the ones of trimming work right away.
  const focusVideo = () => video.focus({ preventScroll: true });
  /// Same, for a click. With the keyboard, the focus stays on the button.
  const then = (action: () => void) => (event: MouseEvent) => {
    action();
    if (event.detail > 0) focusVideo();
  };
</script>

{#snippet jump(key: string, icon: "back10" | "forward10", seconds: number, arrow: string)}
  <button
    type="button"
    class="tool"
    title="{t(locale, key)} ({arrow})"
    aria-label={t(locale, key)}
    onclick={then(() => seek(video.currentTime + seconds))}
  >
    <Icon name={icon} />
  </button>
{/snippet}

<div class="video-controls" role="group" aria-label={t(locale, "player.controls")}>
  {@render jump("player.back10", "back10", -STEP_SECONDS, "←")}
  <button
    type="button"
    class="tool"
    title="{playLabel} ({t(locale, 'player.space')})"
    aria-label={playLabel}
    onclick={then(togglePlay)}
  >
    <span class={["swap", { on: !paused }]}><Icon name="play" /><Icon name="pause" /></span>
  </button>
  {@render jump("player.forward10", "forward10", STEP_SECONDS, "→")}
  <span class="time">{formatShort(time)} / {formatShort(duration)}</span>
  <input
    type="range"
    class="filled"
    min="0"
    max={duration || 1}
    step="any"
    value={time}
    style:--at={duration > 0 ? time / duration : 0}
    disabled={duration <= 0}
    aria-label={t(locale, "player.position")}
    aria-valuetext={formatShort(time)}
    oninput={(event) => seek(event.currentTarget.valueAsNumber)}
    onpointerup={focusVideo}
  />
  <button
    type="button"
    class="tool rate"
    title={t(locale, "player.rate")}
    aria-label="{t(locale, 'player.rate')}: {shownRate}"
    onclick={then(nextRate)}
  >
    {shownRate}
  </button>
  <VolumeControl {locale} {sound} onDone={focusVideo} />
  {#if document.fullscreenEnabled}
    <button
      type="button"
      class="tool"
      title="{fullLabel} (F)"
      aria-label={fullLabel}
      onclick={then(toggleFull)}
    >
      <span class={["swap", { on: full }]}><Icon name="maximize" /><Icon name="minimize" /></span>
    </button>
  {/if}
</div>

<style>
  .video-controls {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .video-controls > input {
    flex: 1;
    min-width: 0;
  }

  .time {
    flex: none;
    padding: 0 4px;
    color: var(--muted);
    font-size: var(--size-sm);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .rate {
    font-size: var(--size-sm);
    font-variant-numeric: tabular-nums;
  }
</style>
