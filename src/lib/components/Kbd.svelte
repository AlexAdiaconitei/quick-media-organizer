<script lang="ts">
  let {
    label,
    text,
    danger = false,
    active = false,
    disabled = false,
    onclick,
  }: {
    /// Several when more than one combination does the same.
    label: string | string[];
    text: string;
    danger?: boolean;
    active?: boolean;
    disabled?: boolean;
    onclick?: () => void;
  } = $props();
</script>

<button
  type="button"
  class="kbd-chip"
  class:danger
  class:active
  {disabled}
  {onclick}
  title={text}
>
  <span class="kbd-keys">
    {#each [label].flat() as key (key)}
      <span class="kbd-key">{key}</span>
    {/each}
  </span>
  <span class="kbd-text">{text}</span>
</button>
