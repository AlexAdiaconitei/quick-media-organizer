<script lang="ts">
  import { openPath } from "@tauri-apps/plugin-opener";
  import { reportError } from "../errorReporter";
  import { t, type Locale } from "../i18n";
  import type { MediaItem } from "../types";
  import PhotoPreview from "./PhotoPreview.svelte";
  import VideoViewer from "./VideoViewer.svelte";

  let {
    locale,
    item,
    videoRef = $bindable<HTMLVideoElement | null>(null),
    demoMode = false,
    videoWithSound = false,
    startAt,
    onError = () => {},
  }: {
    locale: Locale;
    item: MediaItem | null | undefined;
    videoRef?: HTMLVideoElement | null;
    demoMode?: boolean;
    videoWithSound?: boolean;
    /// Where to start a video, in seconds. Asked once each time one is shown.
    startAt?: (path: string) => number;
    onError?: (message: string) => void;
  } = $props();

  const mediaKey = $derived(`${item?.paths[0] ?? ""}|${item?.size_bytes ?? 0}`);

  const previewPath = $derived(item?.paths[0] ?? "");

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
            {startAt}
            bind:videoRef
            onOpenExternal={() => void openInDefaultApp()}
          />
        {:else}
          <PhotoPreview {locale} {item} {demoMode} onOpenExternal={() => void openInDefaultApp()} />
        {/if}
      </div>
    {/key}
  {/if}
</div>
