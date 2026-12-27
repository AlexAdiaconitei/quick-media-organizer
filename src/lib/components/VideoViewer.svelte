<script lang="ts">
  import type { Locale } from "../i18n";
  import { VideoPreview } from "../preview/videoPreview.svelte";
  import type { Sound } from "../state/sound.svelte";
  import type { MediaItem } from "../types";
  import VideoControls from "./VideoControls.svelte";
  import VideoPreviewStatus from "./VideoPreviewStatus.svelte";

  let {
    locale,
    item,
    mediaKey,
    videoRef = $bindable<HTMLVideoElement | null>(null),
    demoMode = false,
    sound,
    startAt = () => 0,
    onOpenExternal,
  }: {
    locale: Locale;
    item: MediaItem;
    /// Different for each video, and for the same one once its bytes change.
    mediaKey: string;
    videoRef?: HTMLVideoElement | null;
    demoMode?: boolean;
    sound: Sound;
    startAt?: (path: string) => number;
    onOpenExternal: () => void;
  } = $props();

  let preview = $state.raw<VideoPreview | null>(null);
  // Not `item` itself: every answer of the backend brings another object, and
  // the video would start over.
  const path = $derived(item.paths[0]);

  $effect(() => {
    if (demoMode) return;
    const opened = new VideoPreview(path, mediaKey, startAt(path));
    preview = opened;
    return () => {
      opened.close();
      preview = null;
    };
  });

  const url = $derived(demoMode ? path : preview?.url);

  const HIDE_AFTER_MS = 2500;

  let player = $state<HTMLElement | null>(null);
  /// Nobody is moving the pointer. In full screen the controls go away.
  let still = $state(false);
  let timer = 0;

  function wake() {
    still = false;
    clearTimeout(timer);
    timer = window.setTimeout(() => (still = true), HIDE_AFTER_MS);
  }

  $effect(() => () => clearTimeout(timer));
</script>

{#if url}
  <!-- Only to know that someone is there. -->
  <div
    class={["player", { still }]}
    role="presentation"
    bind:this={player}
    onpointermove={wake}
    onkeydowncapture={wake}
  >
    <div class="picture">
      <video
        bind:this={videoRef}
        class="preview-media"
        src={url}
        poster={preview?.posterUrl}
        data-media={mediaKey}
        tabindex="0"
        aria-label={item.file_name}
        autoplay
        muted={!sound.on}
        playsinline
        {@attach preview?.connect}
        {@attach sound.connect}
      ></video>
    </div>
    {#if videoRef && player}
      <VideoControls {locale} video={videoRef} {player} {sound} />
    {/if}
  </div>
{/if}
{#if preview}
  <VideoPreviewStatus {locale} {preview} name={item.file_name} {onOpenExternal} />
{/if}

<style>
  .player {
    display: grid;
    grid-template-rows: minmax(0, 1fr) auto;
    gap: 12px;
    width: 100%;
    height: 100%;
  }

  .picture {
    display: flex;
    align-items: center;
    justify-content: center;
    min-width: 0;
    min-height: 0;
  }

  .player:fullscreen {
    position: relative;
    display: block;
    background: var(--preview-bg);
  }

  .player:fullscreen .picture {
    height: 100%;
  }

  .player:fullscreen video {
    width: 100%;
    height: 100%;
  }

  .player:fullscreen :global(.video-controls) {
    position: absolute;
    inset: auto 16px 16px;
    padding: 8px 12px;
    border-radius: var(--radius-lg);
    background: var(--bg-elevated);
    transition: opacity var(--move);
  }

  .player.still:fullscreen {
    cursor: none;
  }

  .player.still:fullscreen :global(.video-controls:not(:hover, :has(:focus-visible))) {
    opacity: 0;
  }
</style>
