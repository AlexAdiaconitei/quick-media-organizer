<script lang="ts">
  import Kbd from "./Kbd.svelte";
  import { t, type Locale } from "../i18n";
  import { modLabel, skipModLabel } from "../shortcuts";

  let { locale }: { locale: Locale } = $props();
</script>

<!-- How the app works in three steps: the first time, and later in Help. -->
<div class="welcome-steps">
  <div class="welcome-step">1. {t(locale, "welcomeStep1")}</div>
  <div class="welcome-step">
    2. {t(locale, "welcomeStep2")}
    <div class="shortcut-row" style:margin-top="0.75rem">
      <Kbd label="Enter" text={t(locale, "shortcuts.enter")} />
      <Kbd label={modLabel("F")} text={t(locale, "shortcuts.folder")} />
      <Kbd label={modLabel("D")} text={t(locale, "shortcuts.delete")} danger />
      <Kbd label={skipModLabel()} text={t(locale, "shortcuts.space")} />
    </div>
  </div>
  <div class="welcome-step">3. {t(locale, "welcomeStep3")}</div>
</div>
