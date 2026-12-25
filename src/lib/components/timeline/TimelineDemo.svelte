<script lang="ts">
  /// Development only: the timeline over a made-up two hour match, or over a
  /// real file with `?video=<url>`. Also `parts=50`, `locale=es`, `fps=` and
  /// `backdrop=1`.
  import { onMount } from "svelte";

  import { demoCanvas, demoFrames, demoOptions, demoSound } from "$lib/editor/demo";
  import { TimelineEditor } from "$lib/editor/editor.svelte";
  import { timelineShortcuts } from "$lib/editor/shortcuts";
  import { timelineVideo } from "$lib/editor/videoPlayer";
  import { isLocale } from "$lib/i18n";
  import { createKeyHandler } from "$lib/keyboard/registry";

  import Timeline from "./Timeline.svelte";

  const params = new URLSearchParams(window.location.search);
  const requested = params.get("locale");
  const locale = isLocale(requested) ? requested : "en";
  const video = params.get("video");
  const editor = new TimelineEditor(demoOptions(params));
  const backdrop = params.has("backdrop")
    ? { frames: demoFrames(editor.durationMs), sound: demoSound(editor.durationMs) }
    : {};

  onMount(() => {
    const handleKeydown = createKeyHandler(timelineShortcuts(editor));
    window.addEventListener("keydown", handleKeydown);
    return () => window.removeEventListener("keydown", handleKeydown);
  });
</script>

<main lang={locale}>
  <div class="screen">
    {#if video}
      <!-- svelte-ignore a11y_media_has_caption -->
      <video src={video} preload="auto" {@attach timelineVideo(editor)}></video>
    {:else}
      <canvas width="640" height="360" {@attach demoCanvas(editor)}></canvas>
    {/if}
  </div>
  <Timeline {locale} {editor} {...backdrop} />
</main>

<style>
  main {
    display: grid;
    grid-template-rows: minmax(0, 1fr) auto;
    grid-template-columns: minmax(0, 1fr);
    height: 100vh;
  }

  .screen {
    display: grid;
    place-items: center;
    min-height: 0;
    background: var(--preview-bg);
  }

  video,
  canvas {
    max-width: 100%;
    max-height: 100%;
    min-height: 0;
  }
</style>
