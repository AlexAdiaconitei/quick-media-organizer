<script lang="ts">
  import { format, t, type Locale } from "../i18n";
  import { VideoPreview } from "../preview/videoPreview.svelte";
  import type { MediaItem } from "../types";

  let {
    locale,
    item,
    mediaKey,
    videoRef = $bindable<HTMLVideoElement | null>(null),
    demoMode = false,
    videoWithSound = false,
    onOpenExternal,
  }: {
    locale: Locale;
    item: MediaItem;
    /// Different for each video, and for the same one once its bytes change.
    mediaKey: string;
    videoRef?: HTMLVideoElement | null;
    demoMode?: boolean;
    videoWithSound?: boolean;
    onOpenExternal: () => void;
  } = $props();

  const FAILURES = {
    cancelled: "preview.failedCancelled",
    noFfmpeg: "preview.failedNoFfmpeg",
    noSpace: "preview.failedNoSpace",
    unreadable: "preview.failedUnreadable",
  } as const;

  let preview = $state.raw<VideoPreview | null>(null);

  $effect(() => {
    if (demoMode) return;
    const opened = new VideoPreview(item.paths[0], mediaKey);
    preview = opened;
    return () => {
      opened.close();
      preview = null;
    };
  });

  const url = $derived(demoMode ? item.paths[0] : preview?.url);
  const percent = $derived(Math.floor((preview?.progress ?? 0) * 100));

  $effect(() => {
    if (!videoRef) return;
    videoRef.muted = !videoWithSound;
    videoRef.volume = 1;
  });
</script>

{#snippet retryButton(label: string)}
  <button type="button" class="ghost-btn" onclick={() => preview?.retry()}>{t(locale, label)}</button>
{/snippet}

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

  {#if preview?.waiting && !preview.failure}
    <p class="video-preview-waiting" role="status">{t(locale, "preview.waitingForPart")}</p>
  {/if}
  {#if preview && preview.mode !== "native"}
    <div class="video-preview-hint">
      {#if preview.mode === "proxy"}
        <span>{t(locale, "preview.proxyHint")}</span>
      {:else if preview.making}
        <span>{format(locale, "preview.lightMaking", { percent })}</span>
        <button type="button" onclick={preview.cancel}>{t(locale, "preview.cancel")}</button>
      {:else if preview.failure}
        <span>
          {preview.failure === "cancelled"
            ? format(locale, "preview.lightStopped", { percent })
            : t(locale, FAILURES[preview.failure])}
        </span>
        <button type="button" onclick={preview.retry}>{t(locale, "preview.resume")}</button>
      {:else}
        <span>{t(locale, "preview.lightHint")}</span>
      {/if}
    </div>
  {/if}
{:else if preview?.failure}
  <div class="video-preview-fallback">
    {#if preview.posterUrl}
      <img class="video-preview-poster" src={preview.posterUrl} alt={item.file_name} />
    {/if}
    <div class="video-preview-copy" role="status">
      <p>{t(locale, FAILURES[preview.failure])}</p>
    </div>
    <div class="video-preview-actions">
      {#if preview.failure !== "unreadable"}{@render retryButton("preview.retry")}{/if}
      <button type="button" class="ghost-btn" onclick={onOpenExternal}>
        {t(locale, "preview.openExternal")}
      </button>
    </div>
  </div>
{:else if preview?.making}
  <div class="video-preview-fallback">
    {#if preview.posterUrl}
      <img class="video-preview-poster" src={preview.posterUrl} alt={item.file_name} />
    {/if}
    <div class="video-preview-copy" role="status">
      <p>
        {preview.mode === "native"
          ? t(locale, "preview.preparing")
          : t(locale, preview.mode === "light" ? "preview.lightStarting" : "preview.copying")}
      </p>
    </div>
    {#if preview.mode === "proxy"}
      <progress max="100" value={percent} aria-label={t(locale, "preview.progress")}></progress>
    {/if}
    <div class="video-preview-actions">
      <button type="button" class="ghost-btn" onclick={preview.cancel}>
        {t(locale, "preview.cancel")}
      </button>
    </div>
  </div>
{/if}
