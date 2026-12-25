<script lang="ts">
  import { format, t, type Locale } from "../i18n";
  import type { BlockProgress } from "../types";

  /// Files are being moved. Nothing else can be done until it is over.
  let {
    locale,
    progress,
    cancelling,
    onCancel,
    onClosed,
  }: {
    locale: Locale;
    progress: BlockProgress;
    cancelling: boolean;
    onCancel: () => void;
    onClosed: () => void;
  } = $props();

  /// The dialog itself takes the focus, and not its button: a key held down
  /// since before would press it.
  function takeFocus(dialog: HTMLElement) {
    const before = document.activeElement;
    dialog.focus();
    return () => {
      if (before instanceof HTMLElement && before !== document.body && before.isConnected) {
        before.focus({ preventScroll: true });
      } else onClosed();
    };
  }
</script>

<div class="modal-backdrop">
  <div
    class="modal-card confirm-card"
    role="dialog"
    aria-modal="true"
    aria-label={t(locale, "bulk.working")}
    tabindex="-1"
    {@attach takeFocus}
  >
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
  </div>
</div>

<style>
  .modal-card {
    outline: none;
  }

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
