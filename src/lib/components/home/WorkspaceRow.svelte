<script lang="ts">
  import { formatCount, openedLabel, workspaceProgress } from "../../home";
  import { format, t } from "../../i18n";
  import { getApp } from "../../state/app.svelte";
  import type { WorkspaceInfo } from "../../types";
  import Icon from "../Icon.svelte";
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
  class={["workspace-row", { selected: selected && !!home.marked, unavailable, opening }]}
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
            <span class="pinned" role="img" aria-label={t(locale, "home.pinned")}>
              <Icon name="pin" size={16} filled />
            </span>
          {/if}
        </span>
        <span class="path" title={folder.path}>{folder.path}</span>
      </span>
      <span class="state">
        <span class="status" class:done={progress?.finished && !unavailable && !job}>
          {#if opening}
            <span class="spinner" aria-hidden="true"></span>
          {:else if unavailable}
            <Icon name="alert" size={16} />
          {:else if progress?.finished && !job}
            <Icon name="check" size={16} />
          {/if}
          {status}
        </span>
        <!-- The status above says the same in words. -->
        {#if progress && !progress.finished && !unavailable}
          <span class="progress-bar" aria-hidden="true">
            <span class="progress-fill" style:--done={progress.percent / 100}></span>
          </span>
        {/if}
        <span class="opened">{openedLabel(locale, folder)}</span>
      </span>
    </button>
  {/if}

  {#if opening}
    <button type="button" class="ghost-btn small" onclick={() => void home.cancelOpening()}>
      {t(locale, "common.cancel")}
    </button>
  {:else if unavailable}
    <button type="button" class="ghost-btn small" onclick={() => void home.locate(folder)}>
      <Icon name="locate" size={16} />
      {t(locale, "home.locate")}
    </button>
  {/if}
  <button
    type="button"
    class="icon-btn more"
    {tabindex}
    aria-label={format(locale, "home.actions", { name: folder.name })}
    aria-haspopup="menu"
    aria-expanded={home.menu?.id === folder.id}
    onclick={(event) => openMenu(event, event.currentTarget)}
  >
    <Icon name="more" />
  </button>
</li>

<style>
  .workspace-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding-right: 8px;
    border: 1px solid transparent;
    border-radius: var(--radius);
  }

  .workspace-row:hover {
    background: var(--surface);
  }

  .selected,
  .selected:hover {
    border-color: var(--border-strong);
    background: var(--surface);
  }

  .workspace-open {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 16px;
    padding: 8px;
    border: 0;
    border-radius: var(--radius);
    background: transparent;
    color: var(--text);
    text-align: left;
  }

  .about {
    flex: 1;
    min-width: 0;
    display: grid;
    /* Without this a long name would go over what is next to it. */
    grid-template-columns: minmax(0, 1fr);
    gap: 4px;
  }

  .name {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: var(--size-lg);
    font-weight: 600;
  }

  .pinned {
    display: flex;
    flex: none;
    color: var(--accent);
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
    font-size: var(--size-sm);
  }

  .state {
    flex: none;
    width: 12.5rem;
    display: grid;
    gap: 4px;
    font-size: var(--size-md);
    font-variant-numeric: tabular-nums;
  }

  .status {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .status:empty {
    display: none;
  }

  .done {
    color: var(--success);
  }

  .unavailable :is(.name-text, .path, .opened) {
    color: var(--muted);
  }

  .unavailable .status {
    color: var(--danger);
  }

  .progress-fill {
    display: block;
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

</style>
