<script lang="ts">
  /// Nothing to show: why, and what to do about it.
  import type { Snippet } from "svelte";

  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons";

  let {
    icon,
    title,
    text,
    role,
    children,
  }: {
    icon?: IconName;
    title?: string;
    text?: string;
    role?: "alert" | "status";
    /// The buttons, the most useful one first.
    children?: Snippet;
  } = $props();
</script>

<div class="nothing" {role}>
  {#if icon}<Icon name={icon} size={32} />{/if}
  {#if title}<h1>{title}</h1>{/if}
  {#if text}<p>{text}</p>{/if}
  {#if children}<div class="actions">{@render children()}</div>{/if}
</div>

<style>
  .nothing {
    display: grid;
    justify-items: center;
    gap: 8px;
    max-width: 34rem;
    margin: auto;
    padding: 24px;
    text-align: center;
  }

  .nothing > :global(.icon) {
    margin-bottom: 8px;
    color: var(--muted);
  }

  h1 {
    margin: 0;
    font-size: var(--size-xl);
    line-height: 1.25;
  }

  p {
    margin: 0;
    color: var(--muted);
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 8px;
    margin-top: 16px;
  }
</style>
