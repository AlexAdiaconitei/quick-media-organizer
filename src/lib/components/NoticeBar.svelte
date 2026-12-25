<script lang="ts">
  /// Everything the app says in passing, and the errors until they are closed.
  import { tick } from "svelte";

  import { restoreFocus } from "../dialogs";
  import { t } from "../i18n";
  import { getApp } from "../state/app.svelte";
  import { noticeText } from "../state/notices.svelte";

  const app = getApp();
  const { notices, preferences } = app;

  const locale = $derived(preferences.locale);
  let dock = $state<HTMLElement>();
  /// A dialog is all there is to see: what is said goes under it.
  const docked = $derived(app.covered ? notices.passing : null);
  const floating = $derived(app.covered ? null : notices.passing);

  /// The window gives the errors the height they take.
  function makeRoom(element: HTMLElement) {
    const root = document.documentElement.style;
    const watch = new ResizeObserver(() => {
      root.setProperty("--notice-h", `${element.offsetHeight}px`);
    });
    watch.observe(element);
    return () => {
      watch.disconnect();
      root.removeProperty("--notice-h");
    };
  }

  async function dismiss(id: number) {
    notices.dismiss(id);
    await tick();
    const next = document.activeElement === document.body && dock?.querySelector("button");
    if (next) next.focus();
    else restoreFocus(app.focusMain);
  }
</script>

<div class="notice-float" role="status">
  {#if floating}
    {#key floating.id}
      <div class={["toast", floating.kind]}>{noticeText(locale, floating)}</div>
    {/key}
  {/if}
</div>

<section class="notice-dock" aria-label={t(locale, "notices.label")} bind:this={dock} {@attach makeRoom}>
  <div role="alert">
    {#each notices.errors as notice (notice.id)}
      <div class="toast error">
        <span>{noticeText(locale, notice)}</span>
        <button
          type="button"
          class="toast-dismiss"
          aria-label={t(locale, "notices.dismiss")}
          title={t(locale, "notices.dismiss")}
          onclick={() => dismiss(notice.id)}>×</button
        >
      </div>
    {/each}
  </div>
  <div role="status">
    {#if docked}<div class={["toast", docked.kind]}>{noticeText(locale, docked)}</div>{/if}
  </div>
</section>
