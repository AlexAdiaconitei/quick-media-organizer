<script lang="ts" generics="T extends string">
  /// A few options with all of them in sight. The mark slides to the chosen one.
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons";

  let {
    label,
    options,
    value,
    disabled = false,
    keepFocus = false,
    class: className = "",
    onchange,
  }: {
    label: string;
    options: { value: T; label: string; icon?: IconName; title?: string; count?: number }[];
    value: T;
    disabled?: boolean;
    /// A click must not take the keyboard away from where it is.
    keepFocus?: boolean;
    class?: string;
    onchange: (value: T) => void;
  } = $props();

  const at = $derived(Math.max(0, options.findIndex((option) => option.value === value)));
</script>

<div
  class={["segmented", className]}
  role="group"
  aria-label={label}
  style:--count={options.length}
  style:--at={at}
>
  {#each options as option (option.value)}
    <button
      type="button"
      aria-pressed={option.value === value}
      title={option.title}
      {disabled}
      onmousedown={(event) => keepFocus && event.preventDefault()}
      onclick={() => onchange(option.value)}
    >
      {#if option.icon}<Icon name={option.icon} size={16} />{/if}
      <span class="segment-text">{option.label}</span>
      {#if option.count}<span class="segment-count">{option.count}</span>{/if}
    </button>
  {/each}
</div>

<style>
  .segment-count {
    font-size: var(--size-xs);
    font-variant-numeric: tabular-nums;
  }
</style>
