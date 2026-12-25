<script lang="ts">
  import { formatPrecise, parseTime } from "$lib/editor/time";
  import { t, type Locale } from "$lib/i18n";

  let {
    locale,
    label,
    value,
    showLabel = false,
    onCommit,
    onDone,
  }: {
    locale: Locale;
    label: string;
    value: number;
    showLabel?: boolean;
    onCommit: (ms: number) => void;
    /// Enter or Escape: the field is finished with the keyboard.
    onDone?: () => void;
  } = $props();

  const errorId = $props.id();

  /// What is being typed, until it is accepted or dropped.
  let draft = $state<string | null>(null);
  const invalid = $derived(draft !== null && parseTime(draft) === null);

  function commit(): boolean {
    if (draft === null) return true;
    const ms = parseTime(draft);
    if (ms === null) return false;
    draft = null;
    onCommit(ms);
    return true;
  }

  function handleKeydown(event: KeyboardEvent) {
    if (event.key === "Enter") {
      event.preventDefault();
      if (commit()) onDone?.();
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      draft = null;
      onDone?.();
    }
  }

  function handleBlur() {
    if (!commit()) draft = null;
  }
</script>

<label class="time-field">
  <span class={{ "visually-hidden": !showLabel }}>{label}</span>
  <input
    type="text"
    inputmode="decimal"
    autocomplete="off"
    spellcheck="false"
    value={draft ?? formatPrecise(value)}
    aria-invalid={invalid}
    aria-describedby={invalid ? errorId : undefined}
    oninput={(event) => (draft = event.currentTarget.value)}
    onfocus={(event) => event.currentTarget.select()}
    onkeydown={handleKeydown}
    onblur={handleBlur}
  />
  {#if invalid}
    <span id={errorId} class="time-error" role="alert">{t(locale, "timeline.timeFormat")}</span>
  {/if}
</label>

<style>
  .time-field {
    position: relative;
    display: inline-flex;
    align-items: center;
    gap: 0.4rem;
    color: var(--muted);
    font-size: 0.78rem;
  }

  .time-field input {
    width: var(--time-field-width, 7.6rem);
    padding: 0.3rem 0.5rem;
    border-radius: 8px;
    font-size: 0.85rem;
    font-variant-numeric: tabular-nums;
    text-align: center;
  }

  .time-field input[aria-invalid="true"] {
    border-color: var(--danger);
  }

  .time-error {
    position: absolute;
    top: calc(100% + 4px);
    right: 0;
    z-index: 5;
    padding: 0.2rem 0.5rem;
    border-radius: 6px;
    background: var(--bg-elevated);
    border: 1px solid var(--danger);
    color: var(--text);
    white-space: nowrap;
  }

  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
