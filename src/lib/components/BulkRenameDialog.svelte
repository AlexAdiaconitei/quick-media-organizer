<script lang="ts">
  import Icon from "./Icon.svelte";
  import Dialog from "./Dialog.svelte";
  import { format, t, translate, type Locale } from "../i18n";
  import type { BulkRename } from "../state/organizer.svelte";

  /// Names many files with a counter, showing the names before doing anything.
  let {
    locale,
    rename,
    warnings,
    onApply,
    onClose,
  }: {
    locale: Locale;
    rename: BulkRename;
    /// What the user has to know that is not on the screen.
    warnings: string[];
    onApply: () => void;
    onClose: () => void;
  } = $props();

  /// More than anyone reads. The rest are only counted.
  const LISTED = 200;

  const uid = $props.id();
  const preview = $derived(rename.plan?.preview ?? null);
  const count = $derived(preview?.count ?? 0);
  const notes = $derived.by(() => {
    if (!preview) return warnings;
    const { sidecars, renamed } = preview;
    return [
      ...warnings,
      ...(sidecars === 1 ? [t(locale, "bulk.sidecar")] : []),
      ...(sidecars > 1 ? [format(locale, "bulk.sidecars", { count: sidecars })] : []),
      ...(renamed > 0 ? [t(locale, "bulk.skippedNumbers")] : []),
    ];
  });

  function submit(event: SubmitEvent) {
    event.preventDefault();
    onApply();
  }
</script>

<Dialog labelledby="{uid}-title" class="bulk-rename-card" {onClose}>
  <form onsubmit={submit}>
    <h2 id="{uid}-title">{t(locale, "bulk.renameTitle")}</h2>
    <div class="fields">
      <label class="name">
        <span class="field-label">{t(locale, "bulk.baseName")}</span>
        <input
          type="text"
          autocomplete="off"
          spellcheck="false"
          {@attach (field) => field.focus()}
          bind:value={rename.base}
          oninput={rename.refresh}
        />
      </label>
      <label class="number">
        <span class="field-label">{t(locale, "bulk.firstNumber")}</span>
        <input
          type="number"
          min="0"
          max="999999"
          step="1"
          bind:value={rename.start}
          oninput={rename.refresh}
        />
      </label>
    </div>

    <!-- It scrolls, so the keyboard has to get to it. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div class="names" role="region" tabindex="0" aria-label={t(locale, "bulk.newNames")}>
      {#if preview}
        <ul>
          {#each preview.names.slice(0, LISTED) as { id, from, to } (id)}
            <li>
              <span class="from">{from}</span>
              <span class="to"><Icon name="right" size={16} />{to}</span>
            </li>
          {/each}
        </ul>
        {#if preview.names.length > LISTED}
          <p>{format(locale, "bulk.moreNames", { count: preview.names.length - LISTED })}</p>
        {/if}
      {:else if rename.error}
        <p role="alert">{translate(locale, rename.error)}</p>
      {:else}
        <p>{t(locale, "bulk.renameHint")}</p>
      {/if}
    </div>

    <div class="notes" role="status">
      {#each notes as note (note)}<p>{note}</p>{/each}
      {#if preview && count === 0}<p>{t(locale, "bulk.nothingToRename")}</p>{/if}
    </div>

    <div class="modal-actions">
      <button type="button" class="ghost-btn" onclick={onClose}>{t(locale, "common.cancel")}</button>
      <button type="submit" class="primary-btn" disabled={count === 0}>
        <Icon name="pencil" />
        {count === 0
          ? t(locale, "bulk.rename")
          : format(locale, count === 1 ? "bulk.renameCount" : "bulk.renameCountMany", { count })}
      </button>
    </div>
  </form>
</Dialog>

<style>
  .fields {
    display: flex;
    gap: 12px;
  }

  .name,
  .number {
    display: grid;
    gap: 6px;
  }

  .name {
    flex: 1;
  }

  .number {
    width: 8rem;
  }

  .fields input {
    width: 100%;
  }

  .names {
    min-height: 6rem;
    /* The list scrolls, and not the card as well. */
    max-height: max(6rem, min(40vh, var(--window-h) - 25rem));
    margin-top: 12px;
    padding: 8px 12px;
    overflow-y: auto;
    border-radius: var(--radius);
    background: var(--bg);
    font-size: var(--size-sm);
  }

  ul {
    display: grid;
    gap: 4px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 12px;
  }

  li span {
    min-width: 0;
    overflow-wrap: anywhere;
  }

  .to {
    display: flex;
    gap: 6px;
  }

  .from,
  p {
    color: var(--muted);
  }

  p {
    margin: 4px 0 0;
    font-size: var(--size-sm);
  }
</style>
