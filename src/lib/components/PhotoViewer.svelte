<script lang="ts">
  import { convertFileSrc } from "@tauri-apps/api/core";
  import { openPath } from "@tauri-apps/plugin-opener";
  import { invokeLogged, reportError } from "../errorReporter";
  import { t, type Locale } from "../i18n";
  import type { MediaFileDiagnosis, MediaItem } from "../types";
  import VideoViewer from "./VideoViewer.svelte";

  let {
    locale,
    item,
    videoRef = $bindable<HTMLVideoElement | null>(null),
    demoMode = false,
    videoWithSound = false,
    onError = () => {},
  }: {
    locale: Locale;
    item: MediaItem | null | undefined;
    videoRef?: HTMLVideoElement | null;
    demoMode?: boolean;
    videoWithSound?: boolean;
    onError?: (message: string) => void;
  } = $props();

  let imageFailed = $state(false);
  let imageIssue = $state<MediaFileDiagnosis["issue"] | null>(null);

  const mediaKey = $derived(`${item?.paths[0] ?? ""}|${item?.size_bytes ?? 0}`);

  $effect(() => {
    void mediaKey;
    imageFailed = false;
    imageIssue = null;
  });

  const previewPath = $derived(item?.paths[0] ?? "");
  const assetUrl = $derived(
    demoMode || !previewPath
      ? previewPath
      : `${convertFileSrc(previewPath)}?v=${encodeURIComponent(mediaKey)}`,
  );

  async function openInDefaultApp() {
    if (!previewPath) return;
    try {
      await openPath(previewPath);
    } catch (error) {
      // Silently swallowing this is what made the button look dead.
      onError(String(error));
      void reportError(String(error), { action: "open_in_default_app", path: previewPath });
    }
  }

  function imageIssueMessage(issue: MediaFileDiagnosis["issue"] | null): string {
    switch (issue) {
      case "empty":
        return t(locale, "preview.imageEmpty");
      case "too_small":
        return t(locale, "preview.imageTooSmall");
      case "content_mismatch":
        return t(locale, "preview.imageContentMismatch");
      case "unknown":
        return t(locale, "preview.imageUnknown");
      default:
        return t(locale, "preview.imageFailed");
    }
  }

  async function handleImageError() {
    imageFailed = true;
    if (!previewPath || demoMode) return;
    try {
      const diagnosis = await invokeLogged<MediaFileDiagnosis>("diagnose_media_file", {
        path: previewPath,
      });
      imageIssue = diagnosis.issue;
    } catch {
      imageIssue = "unknown";
    }
  }
</script>

<div class="preview-panel">
  {#if item}
    {#key mediaKey}
      {#if item.kind === "live_photo"}
        <span class="live-badge">{t(locale, "livePhoto")}</span>
      {/if}

      <div class="preview-stage">
        {#if item.is_video}
          <VideoViewer
            {locale}
            {item}
            {mediaKey}
            {demoMode}
            {videoWithSound}
            bind:videoRef
            onOpenExternal={() => void openInDefaultApp()}
          />
        {:else if imageFailed}
          <div class="video-preview-fallback">
            <div class="video-preview-copy">
              <p>{imageIssueMessage(imageIssue)}</p>
              <p class="preview-file-name">{item.file_name}</p>
              <button type="button" class="ghost-btn" onclick={() => void openInDefaultApp()}>
                {t(locale, "preview.openExternal")}
              </button>
            </div>
          </div>
        {:else}
          <img
            class="preview-media"
            src={assetUrl}
            alt={item.file_name}
            onerror={() => void handleImageError()}
          />
        {/if}
      </div>
    {/key}
  {/if}
</div>
