<script lang="ts">
  import Icon from "./Icon.svelte";
  import { formatClock } from "../editor/time";
  import { invokeLogged } from "../errorReporter";
  import { formatBytes, formatDate } from "../utils";
  import { format, t, type Locale } from "../i18n";
  import { modLabel } from "../shortcuts";
  import type { MediaDetails, MediaItem } from "../types";

  let {
    locale,
    item,
    visible = $bindable(true),
  }: {
    locale: Locale;
    item: MediaItem | null | undefined;
    visible?: boolean;
  } = $props();

  /// Of the file named in `path`, read on its own when the album has not got
  /// to it yet.
  let own = $state.raw<{ path: string; details: MediaDetails } | null>(null);

  const path = $derived(item?.paths[0]);
  const incomplete = $derived(!!item && (!item.width || (item.is_video && !item.duration_ms)));
  const details = $derived(own && own.path === path ? own.details : null);
  const date = $derived(item?.exif_date ?? details?.captured_at ?? item?.modified_at);
  const width = $derived(item?.width ?? details?.width);
  const height = $derived(item?.height ?? details?.height);
  const duration = $derived(item?.duration_ms ?? details?.duration_ms);

  $effect(() => {
    if (!visible || !incomplete || !path) return;
    // A changed file, such as a trimmed video, has other details.
    void item?.size_bytes;
    let left = false;
    invokeLogged<MediaDetails>("get_media_details", { path }).then(
      (details) => {
        if (!left) own = { path, details };
      },
      // Already in the log. The panel just shows less.
      () => {},
    );
    return () => {
      left = true;
    };
  });

  const facts = $derived(
    item
      ? [
          { label: "file", value: item.file_name },
          { label: "date", value: formatDate(date) },
          { label: "size", value: formatBytes(item.size_bytes) },
          ...(width && height ? [{ label: "dimensions", value: `${width}×${height}` }] : []),
          ...(duration ? [{ label: "duration", value: formatClock(duration) }] : []),
        ]
      : [],
  );
  const uid = $props.id();
  const toggleHint = $derived(format(locale, "metadata.toggle", { key: modLabel("M") }));
</script>

{#if item}
  <section class="metadata-panel">
    <button
      type="button"
      class="fold"
      title={toggleHint}
      aria-expanded={visible}
      aria-controls={uid}
      onclick={() => (visible = !visible)}
    >
      <Icon name="right" size={16} />
      {t(locale, "metadata.title")}
    </button>
    <dl class="metadata-grid" id={uid} hidden={!visible}>
      {#each facts as { label, value } (label)}
        <div>
          <dt>{t(locale, `metadata.${label}`)}</dt>
          <dd title={value}>{value}</dd>
        </div>
      {/each}
    </dl>
  </section>
{/if}
