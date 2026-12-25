<script lang="ts">
  /// What the app stores, where and how much, inside the options dialog.
  import { openPath } from "@tauri-apps/plugin-opener";
  import Icon from "./Icon.svelte";
  import { reportError } from "../errorReporter";
  import { format, t, type Locale } from "../i18n";
  import { totalBytes, type StoredFiles } from "../state/storedFiles.svelte";
  import type { StoragePlace } from "../types";
  import { formatBytes } from "../utils";

  let { locale, files }: { locale: Locale; files: StoredFiles } = $props();

  let openFailed = $state(false);

  async function openFolder(path: string) {
    openFailed = false;
    try {
      await openPath(path);
    } catch (error) {
      openFailed = true;
      void reportError(String(error), { action: "open_storage_folder" });
    }
  }
</script>

{#snippet folderButton(path: string, label: string)}
  <button
    type="button"
    class="ghost-btn small"
    aria-label="{t(locale, 'storagePanel.openFolder')}: {label}"
    onclick={() => openFolder(path)}
  >
    <Icon name="folderOpen" size={16} />
    {t(locale, "storagePanel.openFolder")}
  </button>
{/snippet}

{#snippet place(stored: StoragePlace, title: string, hint: string, clearable: boolean)}
  <div class="block">
    <div class="line">
      <strong>{title}</strong>
      <span class="size">{formatBytes(stored.bytes)}</span>
    </div>
    <p>{hint}</p>
    <code>{stored.path}</code>
    <div class="actions">
      {@render folderButton(stored.path, title)}
      {#if clearable}
        <button
          type="button"
          class="ghost-btn small"
          disabled={files.busy || stored.bytes === 0}
          onclick={files.clearCache}
        >
          <Icon name="trash" size={16} />
          {t(locale, "storagePanel.clearCache")}
        </button>
      {/if}
    </div>
  </div>
{/snippet}

<section class="storage" aria-busy={files.busy}>
  <button
    type="button"
    class="toggle"
    aria-expanded={files.expanded}
    aria-controls="storage-details"
    onclick={files.toggle}
  >
    <Icon name="right" />
    <span>
      <span class="title">{t(locale, "storagePanel.title")}</span>
      <span class="option-hint">{t(locale, "storagePanel.hint")}</span>
    </span>
  </button>

  {#if files.expanded}
    <div id="storage-details" class="details">
      {#if files.overview}
        {@const { data, edits, cache, albums, unavailable } = files.overview}
        {@render place(
          data,
          t(locale, "storagePanel.data"),
          t(locale, "storagePanel.dataHint"),
          false,
        )}
        <div class="block">
          <div class="line">
            <strong>{t(locale, "storagePanel.edits")}</strong>
            <span class="size">{formatBytes(edits.bytes)}</span>
          </div>
          <p>
            {edits.count > 0
              ? format(locale, "storagePanel.editsHint", { count: edits.count })
              : t(locale, "storagePanel.noEdits")}
          </p>
        </div>
        {@render place(
          cache,
          t(locale, "storagePanel.cache"),
          t(locale, "storagePanel.cacheHint"),
          true,
        )}

        <div class="block">
          <strong>{t(locale, "storagePanel.backups")}</strong>
          <p>{t(locale, "storagePanel.backupsHint")}</p>
          {#each albums as album (album.path)}
            <div class="album">
              <div class="line">
                <strong>{album.name}</strong>
                {#if album.folder}
                  {@render folderButton(album.folder, album.name)}
                {/if}
              </div>
              <code>{album.path}</code>
              {#if album.interrupted.length > 0}
                <div class="line">
                  <span>
                    {format(locale, "storagePanel.interrupted", {
                      count: album.interrupted.length,
                      size: formatBytes(totalBytes(album.interrupted)),
                    })}
                  </span>
                  <button
                    type="button"
                    class="primary-btn small"
                    disabled={files.busy}
                    onclick={() => files.recover(album)}
                  >
                    <Icon name="restore" size={16} />
                    {t(locale, "storagePanel.recover")}
                  </button>
                </div>
                <p>{t(locale, "storagePanel.interruptedHint")}</p>
                {@render fileList(album.interrupted)}
              {/if}
              {#if album.needed_count > 0}
                <p>
                  {format(locale, "storagePanel.needed", {
                    count: album.needed_count,
                    size: formatBytes(album.needed_bytes),
                  })}
                </p>
              {/if}
              {#if album.orphans.length > 0}
                <div class="line">
                  <span>
                    {format(locale, "storagePanel.orphans", {
                      count: album.orphans.length,
                      size: formatBytes(totalBytes(album.orphans)),
                    })}
                  </span>
                  <button
                    type="button"
                    class="danger-btn small"
                    disabled={files.busy}
                    onclick={() => files.askToDelete(album)}
                  >
                    <Icon name="trash" size={16} />
                    {t(locale, "storagePanel.delete")}
                  </button>
                </div>
                {@render fileList(album.orphans)}
              {/if}
            </div>
          {:else}
            <p>{t(locale, "storagePanel.noBackups")}</p>
          {/each}
          {#if unavailable.length > 0}
            <p>
              {format(locale, "storagePanel.unavailable", { names: unavailable.join(", ") })}
            </p>
          {/if}
        </div>
        {#if openFailed}
          <p role="alert">{t(locale, "storagePanel.cannotOpen")}</p>
        {/if}
      {:else if files.failed}
        <div class="line">
          <span role="alert">{t(locale, "storagePanel.failed")}</span>
          <button type="button" class="ghost-btn small" onclick={files.reload}>
            {t(locale, "storagePanel.retry")}
          </button>
        </div>
      {:else}
        <p role="status">{t(locale, "storagePanel.loading")}</p>
      {/if}
    </div>
  {/if}
</section>

{#snippet fileList(stored: { path: string; name: string; bytes: number }[])}
  <details>
    <summary>{t(locale, "storagePanel.showFiles")}</summary>
    <ul>
      {#each stored as file (file.path)}
        <li title={file.path}>
          <span class="name">{file.name}</span>
          <span class="size">{formatBytes(file.bytes)}</span>
        </li>
      {/each}
    </ul>
  </details>
{/snippet}

<style>
  .storage {
    margin-top: 24px;
    border-top: 1px solid var(--border);
  }

  .toggle {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    padding: 16px 0;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text);
    text-align: left;
  }

  .title {
    font-size: var(--size-md);
  }

  .toggle > :global(.icon) {
    color: var(--muted);
    transition: transform var(--fast);
  }

  .toggle[aria-expanded="true"] > :global(.icon) {
    transform: rotate(90deg);
  }

  .details {
    display: grid;
    gap: 16px;
    padding-bottom: 8px;
  }

  .block,
  .album {
    display: grid;
    gap: 6px;
    min-width: 0;
  }

  .block {
    padding-top: 12px;
    border-top: 1px solid var(--border);
  }

  .album {
    padding: 12px 12px;
    border-radius: var(--radius);
    background: var(--surface);
  }

  .line {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .size {
    flex: none;
    font-variant-numeric: tabular-nums;
  }

  p,
  code,
  summary {
    margin: 0;
    color: var(--muted);
    font-size: var(--size-sm);
    line-height: 1.45;
  }

  code {
    word-break: break-all;
  }

  summary {
    cursor: pointer;
  }

  ul {
    max-height: 9rem;
    margin: 6px 0 0;
    padding: 0;
    overflow: auto;
    list-style: none;
  }

  li {
    display: flex;
    justify-content: space-between;
    gap: 12px;
    padding: 2px 6px 2px 0;
    font-size: var(--size-xs);
  }

  .name {
    min-width: 0;
    overflow-wrap: anywhere;
  }
</style>
