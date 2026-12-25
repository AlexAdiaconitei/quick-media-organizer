<script lang="ts">
  /// The place of the folder's picture. It draws two prints and the diamond of
  /// the logo until there is a thumbnail to show.
  let { url = null }: { url?: string | null } = $props();
</script>

<span class="thumbnail" aria-hidden="true">
  {#if url}
    <img src={url} alt="" decoding="async" />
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
    border-radius: 10px;
    background: rgba(255, 255, 255, 0.045);
  }

  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  rect {
    fill: #1c1c21;
    stroke: rgba(255, 255, 255, 0.2);
    stroke-width: 1.2;
  }

  .front {
    fill: #26262c;
    stroke: rgba(255, 255, 255, 0.32);
  }

  path {
    fill: var(--accent);
    opacity: 0.75;
  }
</style>
