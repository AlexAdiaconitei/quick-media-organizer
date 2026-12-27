<script lang="ts">
  import { openPath } from "@tauri-apps/plugin-opener";
  import { reportError } from "../errorReporter";
  import { t, type Locale } from "../i18n";
  import type { Sound } from "../state/sound.svelte";
  import type { Arrival } from "../state/workspace.svelte";
  import type { MediaItem } from "../types";
  import PhotoPreview from "./PhotoPreview.svelte";
  import VideoViewer from "./VideoViewer.svelte";

  let {
    locale,
    item,
    videoRef = $bindable<HTMLVideoElement | null>(null),
    demoMode = false,
    sound,
    startAt,
    arrival,
    onError = () => {},
  }: {
    locale: Locale;
    item: MediaItem | null | undefined;
    videoRef?: HTMLVideoElement | null;
    demoMode?: boolean;
    sound: Sound;
    /// Where to start a video, in seconds. Asked once each time one is shown.
    startAt?: (path: string) => number;
    /// The side that the next one comes from.
    arrival?: Arrival;
    onError?: (message: string) => void;
  } = $props();

  const mediaKey = $derived(`${item?.paths[0] ?? ""}|${item?.size_bytes ?? 0}`);

  const previewPath = $derived(item?.paths[0] ?? "");

  let stage = $state<HTMLElement | null>(null);

  /// There is nothing before the first one: it gives a little, and goes back.
  $effect(() => {
    if (!arrival?.pulls || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    stage?.animate(
      [
        { transform: "none" },
        { transform: "translateX(28px)", easing: "cubic-bezier(0.3, 1.5, 0.5, 1)" },
        { transform: "none" },
      ],
      { duration: 360, easing: "ease-out" },
    );
  });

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

      <div class="preview-stage" data-from={arrival?.from} bind:this={stage}>
        {#if item.is_video}
          <VideoViewer
            {locale}
            {item}
            {mediaKey}
            {demoMode}
            {sound}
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
