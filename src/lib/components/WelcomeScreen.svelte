<script lang="ts">
  import Logo from "./Logo.svelte";
  import Rules from "./Rules.svelte";
  import SupportBlock from "./SupportBlock.svelte";
  import { t, type Locale } from "../i18n";

  let {
    locale,
    hideSupport = false,
    onStart,
  }: {
    locale: Locale;
    hideSupport?: boolean;
    onStart: () => void;
  } = $props();
</script>

<main class="welcome-screen">
  <div class="welcome-card">
    <Logo />
    <h1>{t(locale, "welcomeTitle")}</h1>
    <Rules {locale} />

    <div class="modal-actions welcome-actions">
      <button class="primary-btn" onclick={onStart} {@attach (button) => button.focus()}>
        {t(locale, "welcomeStart")}
      </button>
      <span class="option-hint">{t(locale, "welcomeLater")}</span>
    </div>

    {#if !hideSupport}
      <SupportBlock {locale} compact />
    {/if}
  </div>
</main>

<style>
  .welcome-card > :global(.brand-mark) {
    width: 40px;
    height: 40px;
    margin: 0 0 16px;
  }

  .welcome-actions {
    align-items: center;
    justify-content: flex-start;
    gap: 16px;
  }
</style>
