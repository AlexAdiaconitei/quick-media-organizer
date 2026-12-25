<script lang="ts">
  import Dialog from "./Dialog.svelte";
  import { format, t, type Locale } from "../i18n";
  import type { BlockProgress } from "../types";

  /// Files are being moved. Nothing else can be done until it is over.
  let {
    locale,
    progress,
    cancelling,
    onCancel,
  }: {
    locale: Locale;
    progress: BlockProgress;
    cancelling: boolean;
    onCancel: () => void;
  } = $props();
</script>

<!-- The dialog keeps the focus, and not its button: a key held down since before
     would press it. -->
<Dialog label={t(locale, "bulk.working")} class="confirm-card">
  <p>{t(locale, cancelling ? "bulk.cancelling" : "bulk.working")}</p>
  <!-- Going back has no steps to count. -->
  <progress
    max={progress.total}
    value={cancelling ? undefined : progress.done + progress.part}
    aria-label={t(locale, "bulk.working")}
  ></progress>
  {#if !cancelling}
    <p class="count">
      {format(locale, "bulk.progress", { done: progress.done, total: progress.total })}
    </p>
  {/if}
  <div class="modal-actions">
    <button type="button" class="ghost-btn" disabled={cancelling} onclick={onCancel}>
      {t(locale, "common.cancel")}
    </button>
  </div>
</Dialog>

<style>
  progress {
    width: 100%;
    accent-color: var(--accent-strong);
  }

  .count {
    margin: 0.4rem 0 0;
    font-size: 0.82rem;
    font-variant-numeric: tabular-nums;
    color: var(--muted);
  }
</style>
