<script lang="ts">
  import Segmented from "../Segmented.svelte";
  import { t, type Locale } from "$lib/i18n";
  import type { VideoEditing } from "$lib/state/videoEditing.svelte";

  let { locale, editing }: { locale: Locale; editing: VideoEditing } = $props();
</script>

<div class="modes">
  <Segmented
    label={t(locale, "clips.mode")}
    value={editing.mode}
    keepFocus
    options={[
      { value: "parts", label: t(locale, "clips.partsMode"), icon: "cut" },
      {
        value: "clips",
        label: t(locale, "clips.clipsMode"),
        icon: "copy",
        count: editing.clips?.list.length,
      },
    ]}
    onchange={(mode) => editing.setMode(mode)}
  />
</div>

<style>
  .modes {
    flex: none;
    padding: 12px;
    border-bottom: 1px solid var(--border);
  }
</style>
