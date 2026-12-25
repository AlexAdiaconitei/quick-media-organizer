<script lang="ts">
  import { formatCount, openedLabel, workspaceProgress } from "../../home";
  import { format, t } from "../../i18n";
  import { getApp } from "../../state/app.svelte";
  import type { WorkspaceInfo } from "../../types";
  import WorkspaceThumbnail from "./WorkspaceThumbnail.svelte";

  let { folder }: { folder: WorkspaceInfo } = $props();

  const { home, preferences, workspace } = getApp();

  const locale = $derived(preferences.locale);
  const selected = $derived(home.selected?.id === folder.id);
  const opening = $derived(workspace.opening?.id === folder.id);
  const unavailable = $derived(folder.availability === "unavailable");
  const progress = $derived(workspaceProgress(folder));
  const job = $derived(home.job(folder.id));
  /// Only one row is reached with Tab; the arrows go through the rest.
  const tabindex = $derived(selected ? 0 : -1);

  const status = $derived.by(() => {
    if (opening) return t(locale, "home.opening");
    if (unavailable) return t(locale, "home.unavailable");
    if (job?.waiting_for) return t(locale, "home.jobWaitingChip");
    if (job) return t(locale, job.running ? "home.jobChip" : "home.jobPendingChip");
    if (folder.availability === "unknown") {
      return t(locale, home.checking ? "home.checking" : "home.noAnswer");
    }
    if (!progress) return "";
    if (progress.finished) return t(locale, "home.finished");
    return format(locale, "home.pending", {
      pending: formatCount(locale, progress.pending),
      total: formatCount(locale, progress.total),
    });
  });

  function openMenu(event: MouseEvent, anchor: HTMLElement) {
    event.preventDefault();
    home.select(folder);
    const box = anchor.getBoundingClientRect();
    // The keyboard's menu key has no pointer to open next to.
    const fromPointer = event.type === "contextmenu" && (event.clientX > 0 || event.clientY > 0);
    home.menu = {
      id: folder.id,
      x: fromPointer ? event.clientX : box.right,
      y: fromPointer ? event.clientY : box.bottom + 4,
    };
  }

  function editName(input: HTMLInputElement) {
    input.focus();
    input.select();
  }

  function onNameKey(event: KeyboardEvent & { currentTarget: HTMLInputElement }) {
    if (event.key !== "Enter" && event.key !== "Escape") return;
    // Neither of them is for the list behind.
    event.preventDefault();
    event.stopPropagation();
    void home.finishRenaming(folder, event.key === "Enter" ? event.currentTarget.value : null);
  }
</script>

<li
  class={["workspace-row", { selected, unavailable, opening }]}
  data-id={folder.id}
  aria-busy={opening}
>
  {#if home.renamingId === folder.id}
    <div class="workspace-open">
      <WorkspaceThumbnail {folder} />
      <span class="about">
        <input
          type="text"
          class="workspace-name-input"
          value={folder.name}
          maxlength="120"
          aria-label={format(locale, "home.renameLabel", { name: folder.name })}
          onkeydown={onNameKey}
          onblur={(event) => void home.finishRenaming(folder, event.currentTarget.value)}
          {@attach editName}
        />
        <span class="path">{folder.path}</span>
      </span>
    </div>
  {:else}
    <button
      type="button"
      class="workspace-open"
      {tabindex}
      aria-current={selected}
      onclick={() => void home.open(folder)}
      onfocus={() => home.select(folder)}
      oncontextmenu={(event) => openMenu(event, event.currentTarget)}
    >
      <WorkspaceThumbnail {folder} />
      <span class="about">
        <span class="name">
          <span class="name-text" title={folder.name}>{folder.name}</span>
          {#if folder.pinned}
            <svg viewBox="0 0 16 16" role="img" aria-label={t(locale, "home.pinned")}>
              <path d="M5 1.5h6l-.8 5 2.3 2.6H8.7L8 14.8 7.3 9.1H3.5l2.3-2.6z" />
            </svg>
          {/if}
        </span>
        <span class="path" title={folder.path}>{folder.path}</span>
      </span>
      <span class="state">
        <span class="status" class:done={progress?.finished && !unavailable && !job}>
          {#if opening}<span class="spinner" aria-hidden="true"></span>{/if}
          {status}
        </span>
        <!-- The status above says the same in words. -->
        {#if progress && !progress.finished && !unavailable}
          <span class="bar" aria-hidden="true">
            <span style:width={`${progress.percent}%`}></span>
          </span>
        {/if}
        <span class="opened">{openedLabel(locale, folder)}</span>
      </span>
    </button>
  {/if}

  {#if opening}
    <button type="button" class="ghost-btn row-action" onclick={() => void home.cancelOpening()}>
      {t(locale, "common.cancel")}
    </button>
  {:else if unavailable}
    <button type="button" class="ghost-btn row-action" onclick={() => void home.locate(folder)}>
      {t(locale, "home.locate")}
    </button>
  {/if}
  <button
    type="button"
    class="more"
    {tabindex}
    aria-label={format(locale, "home.actions", { name: folder.name })}
    aria-haspopup="menu"
    aria-expanded={home.menu?.id === folder.id}
    onclick={(event) => openMenu(event, event.currentTarget)}
  >
    <svg viewBox="0 0 16 16" aria-hidden="true">
      <circle cx="3" cy="8" r="1.4" /><circle cx="8" cy="8" r="1.4" /><circle cx="13" cy="8" r="1.4" />
    </svg>
  </button>
</li>

<style>
  .workspace-row {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    padding-right: 0.6rem;
    border: 1px solid transparent;
    border-radius: var(--radius);
  }

  .workspace-row:hover {
    background: var(--surface);
  }

  .selected,
  .selected:hover {
    border-color: var(--border-strong);
    background: var(--surface-hover);
  }

  .workspace-open {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 1rem;
    padding: 0.6rem;
    border: 0;
    border-radius: var(--radius);
    background: transparent;
    color: var(--text);
    text-align: left;
  }

  .workspace-open:focus-visible,
  .more:focus-visible,
  .row-action:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }

  .about {
    flex: 1;
    min-width: 0;
    display: grid;
    /* Without this a long name would go over what is next to it. */
    grid-template-columns: minmax(0, 1fr);
    gap: 0.2rem;
  }

  .name {
    display: flex;
    align-items: center;
    gap: 0.45rem;
    font-size: 1rem;
    font-weight: 600;
    letter-spacing: -0.01em;
  }

  .name svg {
    flex: none;
    width: 13px;
    height: 13px;
    fill: var(--accent);
  }

  .name-text,
  .path {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .path,
  .opened {
    color: var(--muted);
    font-size: 0.8rem;
  }

  .state {
    flex: none;
    width: 12.5rem;
    display: grid;
    gap: 0.3rem;
    font-size: 0.85rem;
    font-variant-numeric: tabular-nums;
  }

  .status {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }

  .status:empty {
    display: none;
  }

  .done {
    color: var(--accent);
  }

  .done::before {
    content: "";
    width: 7px;
    height: 7px;
    background: currentColor;
    transform: rotate(45deg);
  }

  .unavailable :is(.name-text, .path, .opened) {
    color: var(--muted);
  }

  .unavailable .status {
    color: var(--danger);
  }

  .bar {
    height: 3px;
    overflow: hidden;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.12);
  }

  .bar span {
    display: block;
    height: 100%;
    background: var(--accent);
  }

  .spinner {
    width: 12px;
    height: 12px;
    border: 2px solid var(--border-strong);
    border-top-color: var(--accent);
    border-radius: 50%;
    animation: turn 0.9s linear infinite;
  }

  @keyframes turn {
    to {
      transform: rotate(360deg);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .spinner {
      display: none;
    }
  }

  .row-action {
    flex: none;
    padding: 0.45rem 0.85rem;
    border-color: var(--border-strong);
    font-size: 0.82rem;
  }

  .more {
    flex: none;
    display: grid;
    place-items: center;
    width: 2.1rem;
    height: 2.1rem;
    border: 0;
    border-radius: 999px;
    background: transparent;
  }

  .more:hover,
  .more[aria-expanded="true"] {
    background: var(--accent-soft);
  }

  .more svg {
    width: 16px;
    fill: var(--muted);
  }
</style>
