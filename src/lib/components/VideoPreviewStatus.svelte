<script lang="ts">
  /// What there is to say about a video that does not play as it is: over the
  /// player, or in its place while there is nothing to play.
  import Icon from "./Icon.svelte";
  import { format, t, type Locale } from "../i18n";
  import type { VideoPreview } from "../preview/videoPreview.svelte";

  let {
    locale,
    preview,
    name,
    onOpenExternal,
  }: {
    locale: Locale;
    preview: VideoPreview;
    name: string;
    onOpenExternal: () => void;
  } = $props();

  const FAILURES = {
    cancelled: "preview.failedCancelled",
    noFfmpeg: "preview.failedNoFfmpeg",
    noSpace: "preview.failedNoSpace",
    unreadable: "preview.failedUnreadable",
  } as const;

  const percent = $derived(Math.floor(preview.progress * 100));
</script>

{#snippet retryButton(label: string)}
  <button type="button" class="ghost-btn" onclick={() => preview.retry()}>
    <Icon name="restart" />
    {t(locale, label)}
  </button>
{/snippet}

{#if preview.url}
  {#if preview.waiting && !preview.failure}
    <p class="video-preview-waiting" role="status">{t(locale, "preview.waitingForPart")}</p>
  {/if}
  {#if preview.mode !== "native"}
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
{:else if preview.failure}
  <div class="video-preview-fallback">
    {#if preview.posterUrl}
      <img class="video-preview-poster" src={preview.posterUrl} alt={name} />
    {/if}
    <div class="video-preview-copy" role="status">
      <p>{t(locale, FAILURES[preview.failure])}</p>
    </div>
    <div class="video-preview-actions">
      {#if preview.failure !== "unreadable"}{@render retryButton("preview.retry")}{/if}
      <button type="button" class="ghost-btn" onclick={onOpenExternal}>
        <Icon name="external" />
        {t(locale, "preview.openExternal")}
      </button>
    </div>
  </div>
{:else if preview.making}
  <div class="video-preview-fallback">
    {#if preview.posterUrl}
      <img class="video-preview-poster" src={preview.posterUrl} alt={name} />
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
