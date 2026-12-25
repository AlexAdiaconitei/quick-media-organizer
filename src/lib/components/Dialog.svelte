<script lang="ts">
  /// What every dialog has in common: the page dimmed behind it, a card with a
  /// name, and a keyboard that stays inside until it closes.
  import type { Snippet } from "svelte";

  import { holdFocus } from "../dialogs";
  import { getApp } from "../state/app.svelte";

  let {
    label,
    labelledby,
    role = "dialog",
    class: className = "",
    onClose,
    children,
  }: {
    /// Its name, or the id of the element that has it.
    label?: string;
    labelledby?: string;
    role?: "dialog" | "alertdialog";
    class?: string;
    /// For a click outside. Without it only its buttons close it.
    onClose?: () => void;
    children: Snippet;
  } = $props();

  const hold = holdFocus(getApp().focusMain);
</script>

<div class="modal-backdrop">
  <!-- Only for the mouse: every dialog has a button and Escape. -->
  <div class="modal-scrim" role="presentation" onclick={onClose}></div>
  <div
    class={["modal-card", className]}
    {role}
    aria-modal="true"
    aria-label={label}
    aria-labelledby={labelledby}
    tabindex="-1"
    {@attach hold}
  >
    {@render children()}
  </div>
</div>
