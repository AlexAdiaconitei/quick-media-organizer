<script lang="ts">
  import Dialog from "./Dialog.svelte";
  import Icon from "./Icon.svelte";
  import Kbd from "./Kbd.svelte";
  import Rules from "./Rules.svelte";
  import SupportBlock from "./SupportBlock.svelte";
  import { t, type Locale } from "../i18n";
  import { shortcutReference } from "../keyboard/reference";

  let {
    locale,
    open,
    repositoryUrl = null,
    onClose,
  }: {
    locale: Locale;
    open: boolean;
    repositoryUrl?: string | null;
    onClose: () => void;
  } = $props();

  /// Each screen has keys of its own.
  const PLACES = [
    { title: "home.title", text: "home.helpKeys", icon: "folder" },
    { title: "grid.title", text: "grid.helpKeys", icon: "grid" },
    { title: "shortcuts.edit", text: "editor.helpKeys", icon: "cut" },
  ] as const;
</script>

{#if open}
  <Dialog labelledby="help-title" class="long help-card" {onClose}>
    <h2 id="help-title">{t(locale, "help.title")}</h2>
    <div class="shortcut-row help-keys">
      {#each shortcutReference(locale) as { action, keys, text } (action)}
        <Kbd label={keys} {text} danger={action === "trash"} />
      {/each}
    </div>
    <p>{t(locale, "help.modifierHint")}</p>
    {#each PLACES as { title, text, icon } (title)}
      <details>
        <summary class="fold">
          <Icon name="right" size={16} />
          <Icon name={icon} size={16} />
          {t(locale, title)}
        </summary>
        <p>{t(locale, text)}</p>
      </details>
    {/each}
    <p>{t(locale, "help.faqDeleted")}</p>
    <p>{t(locale, "help.faqDates")}</p>

    <h2 class="rules-title">{t(locale, "home.helpRules")}</h2>
    <Rules {locale} />

    <SupportBlock {locale} compact {repositoryUrl} />

    <div class="modal-actions">
      <button type="button" class="primary-btn" onclick={onClose}>{t(locale, "common.ok")}</button>
    </div>
  </Dialog>
{/if}

<style>
  .help-keys {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(260px, 1fr));
    gap: 2px 16px;
  }

  p {
    margin: 12px 0 0;
    color: var(--muted);
  }

  details {
    margin-top: 8px;
  }

  details p {
    margin: 4px 0 8px 24px;
  }

  summary {
    list-style: none;
    cursor: pointer;
  }

  .rules-title {
    margin-top: 24px;
  }
</style>
