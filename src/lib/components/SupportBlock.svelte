<script lang="ts">
  import Icon from "./Icon.svelte";
  import { LINKS, openExternal } from "../links";
  import { t, type Locale } from "../i18n";

  let {
    locale,
    compact = false,
    repositoryUrl = null,
  }: {
    locale: Locale;
    compact?: boolean;
    /// Repository this build came from; hidden when it cannot be resolved.
    repositoryUrl?: string | null;
  } = $props();
</script>

<div class="support-block" class:support-block-compact={compact}>
  <p class="support-message">{t(locale, "support.message")}</p>
  <div class="support-actions">
    <button
      type="button"
      class="ghost-btn"
      onclick={() => void openExternal(LINKS.buyMeACoffee)}
    >
      <Icon name="coffee" />
      {t(locale, "support.coffee")}
    </button>
    {#if !compact}
      <button
        type="button"
        class="ghost-btn"
        onclick={() => void openExternal(LINKS.email)}
      >
        <Icon name="mail" />
        {t(locale, "support.email")}
      </button>
      <button
        type="button"
        class="ghost-btn"
        onclick={() => void openExternal(LINKS.linkedIn)}
      >
        <Icon name="external" />
        {t(locale, "support.linkedin")}
      </button>
    {/if}
    {#if repositoryUrl}
      <button
        type="button"
        class="ghost-btn"
        onclick={() => void openExternal(repositoryUrl)}
      >
        <Icon name="external" />
        {t(locale, "support.github")}
      </button>
    {/if}
  </div>
</div>
