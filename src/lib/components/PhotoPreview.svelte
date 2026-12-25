<script lang="ts">
  import { convertFileSrc } from "@tauri-apps/api/core";
  import { invokeLogged } from "../errorReporter";
  import { t, type Locale } from "../i18n";
  import Icon from "./Icon.svelte";
  import type { MediaFileDiagnosis, MediaItem, PhotoPreviewInfo } from "../types";

  /// Mounted anew for each photo, so nothing here has to be reset.
  let {
    locale,
    item,
    demoMode = false,
    onOpenExternal,
  }: {
    locale: Locale;
    item: MediaItem;
    demoMode?: boolean;
    onOpenExternal: () => void;
  } = $props();

  /// Formats that not every webview can draw. The backend knows about this one.
  const MAY_NEED_CONVERTING = ["heic", "heif", "tif", "tiff"];

  const ISSUES = {
    empty: "preview.imageEmpty",
    too_small: "preview.imageTooSmall",
    content_mismatch: "preview.imageContentMismatch",
    unknown: "preview.imageUnknown",
  } as const;

  const path = $derived(item.paths[0]);
  const converts = $derived(!demoMode && MAY_NEED_CONVERTING.includes(item.extension));

  let convertedFile = $state<string | null>(null);
  let problem = $state<string | null>(null);

  const url = $derived.by(() => {
    if (demoMode) return path;
    const file = converts ? convertedFile : path;
    const version = encodeURIComponent(`${path}|${item.size_bytes}`);
    return file ? `${convertFileSrc(file)}?v=${version}` : null;
  });

  $effect(() => {
    if (converts) void convert(path);
  });

  async function convert(source: string) {
    try {
      const { file, error } = await invokeLogged<PhotoPreviewInfo>("resolve_photo_preview", {
        path: source,
      });
      if (error === "noFfmpeg") problem = "preview.imageNoFfmpeg";
      else if (error === "unreadable") await diagnose();
      else convertedFile = file;
    } catch {
      problem = "preview.imageFailed";
    }
  }

  async function diagnose() {
    if (demoMode) {
      problem = "preview.imageFailed";
      return;
    }
    try {
      const { issue } = await invokeLogged<MediaFileDiagnosis>("diagnose_media_file", { path });
      problem = ISSUES[issue];
    } catch {
      problem = "preview.imageUnknown";
    }
  }
</script>

{#if problem}
  <div class="video-preview-fallback">
    <div class="video-preview-copy">
      <p>{t(locale, problem)}</p>
      <p class="preview-file-name">{item.file_name}</p>
      <button type="button" class="ghost-btn" onclick={onOpenExternal}>
        <Icon name="external" />
        {t(locale, "preview.openExternal")}
      </button>
    </div>
  </div>
{:else if url}
  <img class="preview-media" src={url} alt={item.file_name} onerror={() => void diagnose()} />
{:else}
  <div class="video-preview-status" role="status">{t(locale, "preview.preparing")}</div>
{/if}
