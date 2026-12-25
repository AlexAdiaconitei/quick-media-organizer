<script lang="ts">
  /// Nothing to show: why, and what to do about it.
  import type { Snippet } from "svelte";

  let {
    title,
    text,
    role,
    children,
  }: {
    title?: string;
    text?: string;
    role?: "alert" | "status";
    /// The buttons, the most useful one first.
    children?: Snippet;
  } = $props();
</script>

<div class="nothing" {role}>
  {#if title}<h1>{title}</h1>{/if}
  {#if text}<p>{text}</p>{/if}
  {#if children}<div class="actions">{@render children()}</div>{/if}
</div>

<style>
  .nothing {
    max-width: 34rem;
    margin: auto;
    padding: 1.5rem;
    text-align: center;
  }

  h1 {
    margin: 0 0 0.75rem;
    font-size: 1.45rem;
    font-weight: 600;
    letter-spacing: -0.025em;
  }

  p {
    margin: 0;
    color: var(--muted);
    line-height: 1.5;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 0.6rem;
    margin-top: 1.4rem;
  }
</style>
