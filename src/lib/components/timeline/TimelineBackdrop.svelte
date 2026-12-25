<script lang="ts">
  import { levels, tiles, type TimelineFrame, type TimelineSound } from "$lib/editor/backdrop";
  import type { Scale } from "$lib/editor/scale";

  let {
    scale,
    frames,
    sound,
  }: { scale: Scale; frames: TimelineFrame[]; sound: TimelineSound | null } = $props();

  const TILE_PX = 114;
  const SOUND_PX = 26;

  const shown = $derived(tiles(scale, frames, TILE_PX));
  const width = $derived(Math.max(0, Math.floor(scale.widthPx)));

  /// Runs again when the view or the sound change.
  function drawSound(canvas: HTMLCanvasElement) {
    if (!sound) return;
    const context = canvas.getContext("2d");
    if (!context) return;
    const heights = levels(scale, sound);
    canvas.width = width;
    canvas.height = SOUND_PX;
    context.fillStyle = getComputedStyle(canvas).color;
    heights.forEach((level, x) => {
      const height = Math.max(1, level * SOUND_PX);
      context.fillRect(x, SOUND_PX - height, 1, height);
    });
  }
</script>

<div class="backdrop" aria-hidden="true">
  {#each shown as tile (tile.index)}
    <img src={tile.url} alt="" draggable="false" style:left="{tile.left}px" style:width="{TILE_PX}px" />
  {/each}
  {#if sound?.peaks.length}
    <canvas {@attach drawSound}></canvas>
  {/if}
</div>

<style>
  .backdrop {
    position: absolute;
    inset: 0;
    pointer-events: none;
  }

  img {
    position: absolute;
    height: 100%;
    object-fit: cover;
  }

  canvas {
    color: var(--accent);
    position: absolute;
    left: 0;
    bottom: 0;
    padding-top: 6px;
    background: linear-gradient(transparent, var(--veil));
  }
</style>
