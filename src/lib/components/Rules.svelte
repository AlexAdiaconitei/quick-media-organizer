<script lang="ts">
  import Icon from "./Icon.svelte";
  import Kbd from "./Kbd.svelte";
  import { t, type Locale } from "../i18n";
  import { modLabel, skipModLabel } from "../shortcuts";

  let { locale }: { locale: Locale } = $props();
</script>

<!-- How the app works in three steps: the first time, and later in Help. -->
<ol class="welcome-steps">
  <li class="welcome-step">
    <Icon name="folderOpen" size={20} />
    <span>{t(locale, "welcomeStep1")}</span>
  </li>
  <li class="welcome-step">
    <Icon name="keyboard" size={20} />
    <span>{t(locale, "welcomeStep2")}</span>
    <div class="shortcut-row">
      <Kbd label="Enter" text={t(locale, "shortcuts.enter")} />
      <Kbd label={modLabel("F")} text={t(locale, "shortcuts.folder")} />
      <Kbd label={modLabel("D")} text={t(locale, "shortcuts.delete")} danger />
      <Kbd label={skipModLabel()} text={t(locale, "shortcuts.space")} />
    </div>
  </li>
  <li class="welcome-step">
    <Icon name="pencil" size={20} />
    <span>{t(locale, "welcomeStep3")}</span>
  </li>
</ol>
