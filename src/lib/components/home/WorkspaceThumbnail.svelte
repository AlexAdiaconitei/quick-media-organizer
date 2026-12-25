<script lang="ts">
  import { invokeLogged } from "../../errorReporter";
  import { thumbnails } from "../../state/thumbnails.svelte";
  import type { MediaItem, WorkspaceInfo } from "../../types";

  /// A picture from the folder. Two prints with the diamond of the logo take
  /// its place until there is one, and in a folder without any.
  let { folder }: { folder: WorkspaceInfo } = $props();

  let cover = $state.raw<MediaItem | null>(null);

  const available = $derived(folder.availability === "available");
  /// The list is read again often; only another place means another cover.
  const place = $derived(available ? folder.path : null);
  const id = $derived(folder.id);
  const thumbnail = $derived(available && cover ? thumbnails.get(cover) : undefined);
  const url = $derived(thumbnail && "url" in thumbnail ? thumbnail.url : null);

  $effect(() => {
    if (!place) return;
    let current = true;
    invokeLogged<MediaItem | null>("get_workspace_cover", { id }).then(
      (item) => {
        if (current) cover = item;
      },
      // Already in the log. The prints stay.
      () => {},
    );
    return () => (current = false);
  });

  $effect(() => {
    if (cover) return thumbnails.want(cover);
  });
</script>

<span class="thumbnail" aria-hidden="true">
  {#if url}
    <img src={url} alt="" decoding="async" onerror={() => cover && thumbnails.lost(cover)} />
  {:else}
    <svg viewBox="0 0 56 56" fill="none">
      <rect x="17" y="11" width="26" height="30" rx="3" transform="rotate(9 30 26)" />
      <rect class="front" x="13" y="15" width="26" height="30" rx="3" />
      <path d="M26 23 32 30 26 37 20 30Z" />
    </svg>
  {/if}
</span>

<style>
  .thumbnail {
    display: block;
    flex: none;
    width: 56px;
    height: 56px;
    overflow: hidden;
    border-radius: var(--radius);
    background: var(--surface);
  }

  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  rect {
    fill: var(--surface);
    stroke: var(--control-line);
    stroke-width: 1.2;
  }

  .front {
    fill: var(--surface-hover);
    stroke: var(--control-line);
  }

  path {
    fill: var(--accent);
    opacity: 0.75;
  }
</style>
