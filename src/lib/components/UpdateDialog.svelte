<script lang="ts">
  import Icon from "./Icon.svelte";
  import Dialog from "./Dialog.svelte";
  import { openExternal } from "../links";
  import { format, t, type Locale } from "../i18n";
  import type { AvailableUpdate } from "../updater";

  let {
    locale,
    open,
    update,
    releasesUrl = null,
    installing = false,
    progress = 0,
    onInstall,
    onClose,
  }: {
    locale: Locale;
    open: boolean;
    update: AvailableUpdate | null;
    releasesUrl?: string | null;
    installing?: boolean;
    progress?: number;
    onInstall: () => void;
    onClose: () => void;
  } = $props();

  function handleKeydown(event: KeyboardEvent) {
    if (event.key === "Escape" && !installing) {
      event.preventDefault();
      onClose();
    }
  }
</script>

<svelte:window onkeydown={open ? handleKeydown : undefined} />

{#if open && update}
  <Dialog labelledby="update-title" class="update-card" onClose={installing ? undefined : onClose}>
    <h2 id="update-title">{t(locale, "update.title")}</h2>
    <p class="update-versions">
      {format(locale, "update.versions", {
        current: update.currentVersion,
        next: update.version,
      })}
    </p>

    {#if update.notes}
      <div class="update-notes">
        <span class="field-label">{t(locale, "update.notes")}</span>
        <pre>{update.notes}</pre>
      </div>
    {:else}
      <p class="option-hint">{t(locale, "update.noNotes")}</p>
    {/if}

    {#if installing}
      <div class="update-progress">
        <div class="progress-bar">
          <div class="progress-fill" style:--done={progress}></div>
        </div>
        <p class="option-hint">{t(locale, "update.installing")}</p>
      </div>
    {/if}

    <div class="modal-actions">
      {#if releasesUrl}
        <button
          type="button"
          class="ghost-btn start"
          onclick={() => void openExternal(releasesUrl)}
        >
          <Icon name="external" />
          {t(locale, "update.viewRelease")}
        </button>
      {/if}
      <button type="button" class="ghost-btn" disabled={installing} onclick={onClose}>
        {t(locale, "update.later")}
      </button>
      <button type="button" class="primary-btn" disabled={installing} onclick={onInstall}>
        <Icon name="download" />
        {t(locale, "update.install")}
      </button>
    </div>
  </Dialog>
{/if}
