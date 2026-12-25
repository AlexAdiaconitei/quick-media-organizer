<script lang="ts">
  import { t } from "../../i18n";
  import { getApp } from "../../state/app.svelte";
  import type { WorkspaceInfo } from "../../types";

  let { folder, x, y }: { folder: WorkspaceInfo; x: number; y: number } = $props();

  const { home, preferences } = getApp();

  const locale = $derived(preferences.locale);
  const unavailable = $derived(folder.availability === "unavailable");
  const entries = $derived([
    { id: "open", key: "Enter", disabled: unavailable, run: home.open },
    { id: folder.pinned ? "unpin" : "pin", run: home.togglePin },
    { id: "rename", key: "F2", run: home.startRenaming },
    { id: "reveal", disabled: unavailable, run: home.reveal },
    { id: "locate", run: home.locate },
    { id: "remove", key: t(locale, "shortcuts.deleteKey"), danger: true, run: home.remove },
  ]);

  let menu: HTMLElement;

  function close() {
    home.menu = null;
  }

  function choose(run: (folder: WorkspaceInfo) => unknown) {
    // Closing takes the menu away, and `folder` with it.
    const chosen = folder;
    close();
    void run(chosen);
  }

  /// Next to where it was asked for, and always inside the window.
  function place(node: HTMLElement) {
    const { width, height } = node.getBoundingClientRect();
    node.style.left = `${Math.max(8, Math.min(x, innerWidth - 8) - width)}px`;
    node.style.top = `${Math.max(8, Math.min(y, innerHeight - 8 - height))}px`;
    node.querySelector<HTMLElement>("button:enabled")?.focus();
  }

  function onkeydown(event: KeyboardEvent) {
    const items = [...menu.querySelectorAll<HTMLElement>("button:enabled")];
    const at = items.indexOf(document.activeElement as HTMLElement);
    const target = {
      ArrowDown: at + 1,
      ArrowUp: at - 1 + items.length,
      Home: 0,
      End: items.length - 1,
    }[event.key];
    if (target !== undefined) items[target % items.length].focus();
    else if (event.key === "Escape" || event.key === "Tab") {
      close();
      void home.focus();
    } else if (event.key === "Enter" || event.key === " ") {
      // The button's own. The one that opened the menu may still be down.
      if (event.repeat) event.preventDefault();
      event.stopPropagation();
      return;
    }
    event.preventDefault();
    event.stopPropagation();
  }
</script>

<svelte:window onresize={close} onblur={close} />

<button
  type="button"
  class="outside"
  tabindex="-1"
  aria-hidden="true"
  onclick={close}
  oncontextmenu={(event) => {
    event.preventDefault();
    close();
  }}
></button>
<div
  class="menu"
  role="menu"
  tabindex="-1"
  aria-label={folder.name}
  bind:this={menu}
  {onkeydown}
  {@attach place}
>
  {#each entries as { id, key, danger, disabled, run } (id)}
    <button type="button" role="menuitem" class:danger {disabled} onclick={() => choose(run)}>
      <span>{t(locale, `home.${id}`)}</span>
      {#if key}<kbd aria-hidden="true">{key}</kbd>{/if}
    </button>
  {/each}
</div>

<style>
  .outside {
    position: fixed;
    inset: 0;
    z-index: 40;
    border: 0;
    background: transparent;
    cursor: default;
  }

  .menu {
    position: fixed;
    z-index: 41;
    min-width: 15rem;
    padding: 0.35rem;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    background: #17171c;
    box-shadow: var(--shadow);
  }

  .menu button {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1.5rem;
    width: 100%;
    padding: 0.5rem 0.7rem;
    border: 0;
    border-radius: 8px;
    background: transparent;
    color: var(--text);
    font-size: 0.88rem;
    text-align: left;
  }

  .menu button:enabled:hover,
  .menu button:focus {
    outline: none;
    background: var(--border-strong);
  }

  .menu .danger {
    color: #ff8f8f;
  }

  kbd {
    color: var(--accent);
    font: inherit;
    font-size: 0.75rem;
  }
</style>
