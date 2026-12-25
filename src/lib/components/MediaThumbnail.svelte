<script module lang="ts">
  const enterCallbacks = new WeakMap<Element, (visible: boolean) => void>();
  let observer: IntersectionObserver | undefined;

  /// One observer for every tile: thousands of them would each cost a pass.
  function watch(node: Element, onChange: (visible: boolean) => void) {
    observer ??= new IntersectionObserver(
      (entries) => {
        for (const entry of entries) enterCallbacks.get(entry.target)?.(entry.isIntersecting);
      },
      { rootMargin: "150px" },
    );
    enterCallbacks.set(node, onChange);
    observer.observe(node);
    return () => {
      enterCallbacks.delete(node);
      observer?.unobserve(node);
    };
  }
</script>

<script lang="ts">
  import { t, type Locale } from "../i18n";
  import { thumbnails } from "../state/thumbnails.svelte";
  import type { MediaItem } from "../types";

  let {
    locale,
    item,
    demoMode = false,
  }: {
    locale: Locale;
    item: MediaItem;
    demoMode?: boolean;
  } = $props();

  let visible = $state(false);

  $effect(() => {
    if (visible && !demoMode) return thumbnails.want(item);
  });

  const thumbnail = $derived(demoMode ? undefined : thumbnails.get(item));
  const url = $derived.by(() => {
    if (demoMode) return item.is_video ? null : item.paths[0];
    return thumbnail && "url" in thumbnail ? thumbnail.url : null;
  });
  const problem = $derived(
    thumbnail && "error" in thumbnail ? t(locale, `thumbnail.${thumbnail.error}`) : null,
  );
</script>

<span
  class="media-thumbnail"
  class:loading={!demoMode && !thumbnail}
  title={problem}
  {@attach (node) => watch(node, (next) => (visible = next))}
>
  {#if url}
    <img src={url} alt="" decoding="async" onerror={() => !demoMode && thumbnails.lost(item)} />
  {:else}
    <span class="extension" data-extension={item.extension}></span>
    {#if problem}<span class="problem">{problem}</span>{/if}
  {/if}
</span>

<style>
  .media-thumbnail {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 2px;
    width: 100%;
    height: 100%;
  }

  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  /* Not a text: it stands for the picture, and the name says it too. */
  .extension::before {
    content: attr(data-extension);
    color: var(--muted);
    font-size: 13px;
    font-weight: 600;
    text-transform: uppercase;
  }

  .loading .extension {
    opacity: 0.5;
  }

  .problem {
    padding: 0 6px;
    font-size: 10px;
    line-height: 1.2;
    text-align: center;
    color: var(--muted);
  }
</style>
