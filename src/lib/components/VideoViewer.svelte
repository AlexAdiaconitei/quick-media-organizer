<script lang="ts">
  import type { Locale } from "../i18n";
  import { VideoPreview } from "../preview/videoPreview.svelte";
  import type { MediaItem } from "../types";
  import VideoPreviewStatus from "./VideoPreviewStatus.svelte";

  let {
    locale,
    item,
    mediaKey,
    videoRef = $bindable<HTMLVideoElement | null>(null),
    demoMode = false,
    videoWithSound = false,
    startAt = () => 0,
    onOpenExternal,
  }: {
    locale: Locale;
    item: MediaItem;
    /// Different for each video, and for the same one once its bytes change.
    mediaKey: string;
    videoRef?: HTMLVideoElement | null;
    demoMode?: boolean;
    videoWithSound?: boolean;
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

  $effect(() => {
    if (!videoRef) return;
    videoRef.muted = !videoWithSound;
    videoRef.volume = 1;
  });
</script>

{#if url}
  <video
    bind:this={videoRef}
    class="preview-media"
    src={url}
    poster={preview?.posterUrl}
    data-media={mediaKey}
    controls
    autoplay
    muted={!videoWithSound}
    playsinline
    {@attach preview?.connect}
  ></video>
{/if}
{#if preview}
  <VideoPreviewStatus {locale} {preview} name={item.file_name} {onOpenExternal} />
{/if}
