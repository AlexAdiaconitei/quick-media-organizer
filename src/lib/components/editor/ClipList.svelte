<script lang="ts">
  import type { ClipEditor } from "$lib/editor/clipEditor.svelte";
  import { duration, type FastStart } from "$lib/editor/fastCut";
  import { formatClock } from "$lib/editor/time";
  import { format, t, type Locale } from "$lib/i18n";
  import TimeField from "../timeline/TimeField.svelte";

  let {
    locale,
    clips,
    early,
    onDone,
  }: {
    locale: Locale;
    clips: ClipEditor;
    /// Clips that a fast cut starts before they were asked to.
    early: FastStart[];
    /// A field is finished with the keyboard.
    onDone: () => void;
  } = $props();

  const uid = $props.id();

  let list: HTMLOListElement;
  let dragged = $state<number | null>(null);

  const allChecked = $derived(clips.list.length > 0 && clips.checked.length === clips.list.length);
  const earlyBy = (startMs: number) => early.find((start) => start.startMs === startMs);
  const seconds = $derived(
    new Intl.NumberFormat(locale, { minimumFractionDigits: 1, maximumFractionDigits: 1 }),
  );

  /// The row under the pointer takes the clip.
  function handleMove(event: PointerEvent) {
    if (dragged === null) return;
    const rows = [...list.children].map((row) => row.getBoundingClientRect());
    const from = clips.list.findIndex(({ id }) => id === dragged);
    const { clientY } = event;
    // Past the middle of the next one: rows can have different heights.
    let to = from;
    while (to > 0 && clientY < (rows[to - 1].top + rows[to - 1].bottom) / 2) to -= 1;
    while (to < rows.length - 1 && clientY > (rows[to + 1].top + rows[to + 1].bottom) / 2) to += 1;
    clips.move(dragged, to);
  }

  function handleDown(event: PointerEvent, id: number) {
    if (event.button !== 0) return;
    // Not by the button: its row changes place while it is being dragged.
    list.setPointerCapture(event.pointerId);
    clips.goTo(id);
    dragged = id;
  }

  function handleUp() {
    if (dragged === null) return;
    dragged = null;
    clips.finishMove();
  }

  function handleGripKey(event: KeyboardEvent, id: number, index: number) {
    if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
    event.preventDefault();
    event.stopPropagation();
    clips.move(id, index + (event.key === "ArrowUp" ? -1 : 1));
    // The row was moved, and the browser forgets who had the focus.
    const grip = event.currentTarget as HTMLElement;
    requestAnimationFrame(() => {
      grip.focus();
      grip.scrollIntoView({ block: "nearest" });
    });
  }

  function handleFieldKey(event: KeyboardEvent & { currentTarget: HTMLInputElement }, name: string) {
    if (event.key !== "Enter" && event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    if (event.key === "Escape") event.currentTarget.value = name;
    onDone();
  }
</script>

<div class="summary">
  <label class="all">
    <input
      type="checkbox"
      checked={allChecked}
      indeterminate={clips.checked.length > 0 && !allChecked}
      disabled={clips.list.length === 0}
      aria-label={t(locale, "clips.checkAll")}
      onchange={(event) => clips.checkAll(event.currentTarget.checked)}
    />
    <strong>
      {format(locale, clips.list.length === 1 ? "clips.one" : "clips.count", {
        count: clips.list.length,
        duration: formatClock(duration(clips.list)),
      })}
    </strong>
  </label>
  <label class="template" title={t(locale, "clips.namesHint")}>
    <span>{t(locale, "clips.names")}</span>
    <span id="{uid}-names" hidden>{t(locale, "clips.namesHint")}</span>
    <input
      type="text"
      autocomplete="off"
      spellcheck="false"
      aria-describedby="{uid}-names"
      value={clips.template}
      onchange={(event) => {
        clips.setTemplate(event.currentTarget.value);
        event.currentTarget.value = clips.template;
      }}
      onkeydown={(event) => handleFieldKey(event, clips.template)}
    />
  </label>
</div>

<div class="scroll">
  <ol
    bind:this={list}
    aria-label={t(locale, "clips.list")}
    onpointermove={handleMove}
    onpointerup={handleUp}
    onlostpointercapture={handleUp}
  >
    {#each clips.list as clip, index (clip.id)}
      {@const { id, startMs, endMs } = clip}
      {@const number = index + 1}
      {@const start = earlyBy(startMs)}
      {@const isPlaying = clips.playing?.id === id}
      <li class={["clip", { selected: clips.selected?.id === id, dragged: dragged === id }]}>
        <input
          type="checkbox"
          class="check"
          checked={clips.isChecked(id)}
          aria-label={format(locale, "clips.check", { number })}
          onchange={(event) => clips.check(id, event.currentTarget.checked)}
        />
        <button
          type="button"
          class="grip"
          title={format(locale, "clips.move", { number })}
          aria-label={format(locale, "clips.move", { number })}
          onpointerdown={(event) => handleDown(event, id)}
          onkeydown={(event) => handleGripKey(event, id, index)}
          onblur={clips.finishMove}
          onclick={() => clips.goTo(id)}
        >
          {number}
        </button>
        <input
          type="text"
          class="name"
          autocomplete="off"
          spellcheck="false"
          aria-label={format(locale, "clips.clipName", { number })}
          value={clips.nameOf(clip)}
          onfocus={(event) => {
            clips.select(id);
            event.currentTarget.select();
          }}
          onchange={(event) => {
            clips.rename(id, event.currentTarget.value);
            // Left empty, it goes back to the one it had.
            event.currentTarget.value = clips.nameOf(clips.list[index]);
          }}
          onkeydown={(event) => handleFieldKey(event, clips.nameOf(clip))}
        />
        <div class="actions">
          <button
            type="button"
            title={isPlaying ? t(locale, "clips.stop") : format(locale, "clips.play", { number })}
            aria-label={isPlaying ? t(locale, "clips.stop") : format(locale, "clips.play", { number })}
            onclick={() => (isPlaying ? clips.timeline.pause() : clips.play(id))}
          >
            <svg viewBox="0 0 12 12" aria-hidden="true">
              <path d={isPlaying ? "M2 2h8v8H2z" : "M3 1.5v9l7-4.5z"} />
            </svg>
          </button>
          <button
            type="button"
            title={format(locale, "clips.duplicateOne", { number })}
            aria-label={format(locale, "clips.duplicateOne", { number })}
            onclick={() => clips.duplicate(id)}
          >
            <svg viewBox="0 0 12 12" aria-hidden="true">
              <path class="line" d="M4 4h6.5v6.5H4zM1.5 8V1.5H8" />
            </svg>
          </button>
          <button
            type="button"
            title={format(locale, "clips.removeOne", { number })}
            aria-label={format(locale, "clips.removeOne", { number })}
            onclick={() => clips.remove(id)}
          >
            <svg viewBox="0 0 12 12" aria-hidden="true">
              <path class="line" d="M2.5 2.5l7 7M9.5 2.5l-7 7" />
            </svg>
          </button>
        </div>

        <div class="times">
          <TimeField
            {locale}
            label={format(locale, "clips.clipStart", { number })}
            value={startMs}
            onCommit={(ms) => clips.setEdge(id, "start", ms)}
            {onDone}
          />
          <TimeField
            {locale}
            label={format(locale, "clips.clipEnd", { number })}
            value={endMs}
            onCommit={(ms) => clips.setEdge(id, "end", ms)}
            {onDone}
          />
          <TimeField
            {locale}
            label={format(locale, "clips.clipLength", { number })}
            value={endMs - startMs}
            onCommit={(ms) => clips.setLength(id, ms)}
            {onDone}
          />
        </div>
        <div class="actions order">
          {#each [-1, 1] as step (step)}
            {@const label = format(locale, step < 0 ? "clips.moveUp" : "clips.moveDown", { number })}
            <button
              type="button"
              title={label}
              aria-label={label}
              disabled={!clips.list[index + step]}
              onclick={() => {
                clips.move(id, index + step);
                clips.finishMove();
              }}
            >
              <svg viewBox="0 0 12 12" aria-hidden="true">
                <path class="line" d={step < 0 ? "M2.5 7.5L6 4l3.5 3.5" : "M2.5 4.5L6 8l3.5-3.5"} />
              </svg>
            </button>
          {/each}
        </div>
        {#if start}
          <p class="early" title={t(locale, "editor.startsEarlierHint")}>
            {format(locale, "editor.startsEarlier", {
              seconds: seconds.format((startMs - start.realMs) / 1000),
            })}
          </p>
        {:else if startMs > 0}
          <!-- It is known a moment later: the rows below must not move then. -->
          <div class="early-room"></div>
        {/if}
      </li>
    {/each}
  </ol>
  {#if clips.list.length === 0}
    <p class="none" role="status">{t(locale, "clips.none")}</p>
  {/if}
</div>

<style>
  .summary {
    flex: none;
    display: grid;
    gap: 0.45rem;
    padding: 0.55rem 0.75rem;
    border-bottom: 1px solid var(--border);
    font-size: 0.8rem;
    font-variant-numeric: tabular-nums;
  }

  .all,
  .template {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }

  .template {
    color: var(--muted);
  }

  .template input,
  .name {
    flex: 1;
    min-width: 0;
    padding: 0.25rem 0.45rem;
    border-radius: 6px;
    font-size: 0.8rem;
  }

  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
  }

  ol {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .clip {
    --time-field-width: 100%;
    display: grid;
    grid-template-columns: auto 1.7rem minmax(0, 1fr) auto;
    align-items: center;
    gap: 0.3rem 0.4rem;
    padding: 0.4rem 0.75rem;
    border-bottom: 1px solid var(--border);
  }

  .clip.selected {
    background: var(--accent-soft);
  }

  .clip.dragged {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }

  .check {
    margin: 0;
  }

  .times {
    grid-column: 1 / 4;
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 0.3rem;
  }

  .times :global(.time-field) {
    min-width: 0;
  }

  /* Three times to the thousandth have to fit side by side. */
  .times :global(.time-field input) {
    padding: 0.2rem 0;
    font-size: 0.7rem;
    letter-spacing: -0.01em;
  }

  .actions {
    display: flex;
    gap: 1px;
  }

  .order {
    justify-content: flex-end;
  }

  button {
    display: grid;
    place-items: center;
    width: 1.6rem;
    height: 1.6rem;
    padding: 0;
    border: 1px solid transparent;
    border-radius: 6px;
    background: transparent;
    color: var(--muted);
    font-size: 0.8rem;
  }

  button:hover:not(:disabled) {
    border-color: var(--accent);
    color: var(--text);
  }

  button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }

  .grip {
    width: 100%;
    border-color: var(--border-strong);
    background: var(--surface-hover);
    color: var(--text);
    cursor: grab;
    touch-action: none;
  }

  .dragged .grip {
    cursor: grabbing;
  }

  svg {
    width: 12px;
    height: 12px;
    fill: currentColor;
  }

  .line {
    fill: none;
    stroke: currentColor;
    stroke-width: 1.4;
  }

  .early,
  .early-room {
    grid-column: 1 / -1;
    height: 1lh;
    margin: 0;
    font-size: 0.75rem;
  }

  .early {
    color: var(--accent);
    font-variant-numeric: tabular-nums;
  }

  .early::before {
    content: "";
    display: inline-block;
    width: 0.7rem;
    margin-right: 0.35rem;
    border-top: 2px dashed currentColor;
    vertical-align: middle;
  }

  .none {
    margin: 0.9rem 0.75rem;
    color: var(--muted);
    font-size: 0.84rem;
    line-height: 1.5;
  }
</style>
