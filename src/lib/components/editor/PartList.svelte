<script lang="ts">
  import type { TimelineEditor } from "$lib/editor/editor.svelte";
  import type { FastStart } from "$lib/editor/fastCut";
  import { complement } from "$lib/editor/segments";
  import { formatClock } from "$lib/editor/time";
  import { format, t, type Locale } from "$lib/i18n";
  import Icon from "../Icon.svelte";
  import TimeField from "../timeline/TimeField.svelte";

  let {
    locale,
    editor,
    early,
    onDone,
  }: {
    locale: Locale;
    editor: TimelineEditor;
    /// Parts that a fast cut starts before they were asked to.
    early: FastStart[];
    /// A field is finished with the keyboard.
    onDone: () => void;
  } = $props();

  /// The whole video in order: what stays and what goes.
  const rows = $derived(
    [
      ...editor.segments.map((part, index) => ({ ...part, key: `part-${part.id}`, number: index + 1 })),
      ...complement(editor.segments, editor.durationMs).map((gap) => ({
        ...gap,
        key: `gap-${gap.startMs}`,
        id: 0,
        number: 0,
      })),
    ].sort((a, b) => a.startMs - b.startMs),
  );
  const earlyBy = (startMs: number) => early.find((start) => start.startMs === startMs);

  const seconds = $derived(
    new Intl.NumberFormat(locale, { minimumFractionDigits: 1, maximumFractionDigits: 1 }),
  );

  function goTo(id: number, startMs: number) {
    editor.select(id);
    editor.seek(startMs);
  }
</script>

<div class="heads" aria-hidden="true">
  <span></span>
  <span>{t(locale, "editor.start")}</span>
  <span>{t(locale, "editor.end")}</span>
  <span>{t(locale, "editor.length")}</span>
</div>
<ol aria-label={t(locale, "editor.parts")}>
  {#each rows as { key, id, number, startMs, endMs } (key)}
    {#if number}
      {@const start = earlyBy(startMs)}
      <li class={["part", { selected: editor.selected?.id === id }]}>
        <button
          type="button"
          class="number"
          title={format(locale, "editor.goToPart", { number })}
          aria-label={format(locale, "editor.goToPart", { number })}
          onclick={() => goTo(id, startMs)}
        >
          {number}
        </button>
        <TimeField
          {locale}
          label={format(locale, "editor.partStart", { number })}
          value={startMs}
          onCommit={(ms) => editor.setEdge(id, "start", ms)}
          {onDone}
        />
        <TimeField
          {locale}
          label={format(locale, "editor.partEnd", { number })}
          value={endMs}
          onCommit={(ms) => editor.setEdge(id, "end", ms)}
          {onDone}
        />
        <TimeField
          {locale}
          label={format(locale, "editor.partLength", { number })}
          value={endMs - startMs}
          onCommit={(ms) => editor.setLength(id, ms)}
          {onDone}
        />
        <button
          type="button"
          class="remove"
          title={format(locale, "editor.removePart", { number })}
          aria-label={format(locale, "editor.removePart", { number })}
          onclick={() => editor.removePart(id)}
        >
          <Icon name="close" size={16} />
        </button>
        {#if start}
          {@const text = start.gapStays ? "editor.gapStays" : "editor.startsEarlier"}
          <p class="early" title={t(locale, `${text}Hint`)}>
            {format(locale, text, { seconds: seconds.format((startMs - start.realMs) / 1000) })}
          </p>
        {:else if startMs > 0}
          <!-- It is known a moment later: the rows below must not move then. -->
          <div class="early-room"></div>
        {/if}
      </li>
    {:else}
      <li class="gap">
        <span>{format(locale, "editor.removed", { duration: formatClock(endMs - startMs) })}</span>
        <button
          type="button"
          aria-label={format(locale, "editor.restoreRange", {
            start: formatClock(startMs),
            end: formatClock(endMs),
          })}
          onclick={() => editor.restore(startMs)}
        >
          <Icon name="restore" size={16} />
          {t(locale, "editor.restore")}
        </button>
      </li>
    {/if}
  {/each}
</ol>
{#if editor.segments.length === 0}
  <p class="nothing" role="status">{t(locale, "editor.nothingLeft")}</p>
{/if}

<style>
  .heads,
  .part {
    --time-field-width: 100%;
    display: grid;
    grid-template-columns: 1.6rem repeat(3, minmax(0, 1fr)) 1.6rem;
    align-items: center;
    gap: 4px;
    padding: 4px 12px;
  }

  .heads {
    color: var(--muted);
    font-size: var(--size-xs);
    text-align: center;
  }

  ol {
    margin: 0;
    padding: 0 0 8px;
    list-style: none;
  }

  .part.selected {
    background: var(--accent-soft);
  }

  /* Three times to the thousandth have to fit side by side. */
  .part :global(.time-field input) {
    padding-inline: 2px;
    font-size: var(--size-sm);
  }

  .part :global(.time-field) {
    min-width: 0;
  }

  .number,
  .remove {
    display: grid;
    place-items: center;
    height: 1.6rem;
    padding: 0;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--muted);
    font-size: var(--size-sm);
  }

  .number {
    border-color: var(--border-strong);
    background: var(--surface-hover);
    color: var(--text);
  }

  .number:hover,
  .remove:hover {
    border-color: var(--accent);
    color: var(--text);
  }

  .early,
  .early-room {
    grid-column: 2 / -1;
    height: 1lh;
    margin: 0 0 2px;
    font-size: var(--size-xs);
  }

  .early {
    color: var(--accent);
    font-variant-numeric: tabular-nums;
  }

  .early::before {
    content: "";
    display: inline-block;
    width: 0.7rem;
    margin-right: 6px;
    border-top: 2px dashed currentColor;
    vertical-align: middle;
  }

  .gap {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 2px 12px 2px 44px;
    color: var(--muted);
    font-size: var(--size-xs);
    font-variant-numeric: tabular-nums;
    background: repeating-linear-gradient(
      -45deg,
      transparent 0 6px,
      var(--surface) 6px 7px
    );
  }

  .gap button {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 24px;
    padding: 0 8px;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text);
  }

  .gap button:hover {
    background: var(--surface-hover);
  }

  .nothing {
    margin: 8px 12px;
    color: var(--muted);
    font-size: var(--size-sm);
  }
</style>
