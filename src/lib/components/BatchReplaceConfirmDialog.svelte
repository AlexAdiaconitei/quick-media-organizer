<script lang="ts">
  import Dialog from "./Dialog.svelte";
  import { format, t, type Locale } from "../i18n";
  import { modLabel } from "../shortcuts";
  import { formatSize } from "../batch";

  let {
    locale,
    open,
    fileCount,
    totalBytes,
    backupFolders,
    undoIn,
    onConfirm,
    onCancel,
  }: {
    locale: Locale;
    open: boolean;
    fileCount: number;
    totalBytes: number;
    backupFolders: string[];
    /// The folder where it could be undone, if one is open.
    undoIn: string | null;
    onConfirm: () => void;
    onCancel: () => void;
  } = $props();

  /// More would not fit, and they all follow the same rule.
  const shownFolders = $derived(backupFolders.slice(0, backupFolders.length > 5 ? 4 : 5));
  const hidden = $derived(backupFolders.length - shownFolders.length);

  let acknowledged = $state(false);
  let cancelButton = $state<HTMLButtonElement | null>(null);

  // Reset on every open: consent is never carried over from a previous run.
  $effect(() => {
    if (open) {
      acknowledged = false;
      queueMicrotask(() => cancelButton?.focus());
    }
  });

  function handleKeydown(event: KeyboardEvent) {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      onCancel();
    }
  }
</script>

<svelte:window onkeydown={open ? handleKeydown : undefined} />

{#if open}
  <Dialog
    role="alertdialog"
    labelledby="replace-confirm-title"
    class="replace-confirm-card"
    onClose={onCancel}
  >
    <h2 id="replace-confirm-title">{t(locale, "batch.replaceConfirm.title")}</h2>
    <p class="replace-summary">
      {format(locale, "batch.replaceConfirm.summary", {
        count: fileCount,
        size: formatSize(totalBytes),
      })}
    </p>

    <ul class="replace-points">
      <li>
        {#if backupFolders.length === 1}
          {format(locale, "batch.replaceConfirm.point1", { path: backupFolders[0] })}
        {:else}
          {t(locale, "batch.replaceConfirm.point1Many")}
          <ul class="backup-folders">
            {#each shownFolders as folder (folder)}
              <li>{folder}</li>
            {/each}
            {#if hidden > 0}
              <li>{format(locale, "batch.replaceConfirm.point1More", { count: hidden })}</li>
            {/if}
          </ul>
        {/if}
      </li>
      <li>{t(locale, "batch.replaceConfirm.point2")}</li>
      <li>{t(locale, "batch.replaceConfirm.point3")}</li>
      <li>{t(locale, "batch.replaceConfirm.point4")}</li>
      <li>
        {#if undoIn}
          {format(locale, "batch.replaceConfirm.point5", {
            key: modLabel("Z"),
            folder: undoIn.split(/[\\/]/).filter(Boolean).at(-1) ?? undoIn,
          })}
        {:else}
          {t(locale, "batch.replaceConfirm.point5NoFolder")}
        {/if}
      </li>
      <li>{t(locale, "batch.replaceConfirm.point6")}</li>
    </ul>

    <label class="checkbox-row acknowledge-row">
      <input type="checkbox" bind:checked={acknowledged} />
      <span>{t(locale, "batch.replaceConfirm.acknowledge")}</span>
    </label>

    <div class="modal-actions">
      <button
        type="button"
        class="primary-btn"
        bind:this={cancelButton}
        onclick={onCancel}
      >
        {t(locale, "batch.replaceConfirm.cancel")}
      </button>
      <button
        type="button"
        class="danger-btn"
        disabled={!acknowledged}
        onclick={onConfirm}
      >
        {t(locale, "batch.replaceConfirm.confirm")}
      </button>
    </div>
  </Dialog>
{/if}
