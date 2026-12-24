<script lang="ts">
  import Kbd from "./Kbd.svelte";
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
</script>

{#if open}
  <div class="modal-backdrop">
    <button
      type="button"
      class="modal-scrim"
      aria-label={t(locale, "common.close")}
      onclick={onClose}
    ></button>
    <div
      class="modal-card"
      role="dialog"
      aria-modal="true"
      tabindex="-1"
    >
      <h2>{t(locale, "help.title")}</h2>
      <div class="shortcut-row">
        {#each shortcutReference(locale) as { action, keys, text } (action)}
          <Kbd label={keys} {text} danger={action === "trash"} />
        {/each}
      </div>
      <p>{t(locale, "help.faqDeleted")}</p>
      <p>{t(locale, "help.faqDates")}</p>
      <p>{t(locale, "help.modifierHint")}</p>

      <SupportBlock {locale} compact {repositoryUrl} />

      <div class="modal-actions">
        <button type="button" class="primary-btn" onclick={onClose}>{t(locale, "common.ok")}</button>
      </div>
    </div>
  </div>
{/if}
