<script lang="ts">
  import { formatSize } from "$lib/batch";
  import { formatClock } from "$lib/editor/time";
  import { invokeLogged } from "$lib/errorReporter";
  import { format, t, translate, type Locale } from "$lib/i18n";
  import type { Notices } from "$lib/state/notices.svelte";
  import type { VideoEditing } from "$lib/state/videoEditing.svelte";
  import type { ExportDestination } from "$lib/state/videoExport.svelte";
  import Select from "../Select.svelte";

  let {
    locale,
    editing,
    notices,
  }: {
    locale: Locale;
    editing: VideoEditing;
    notices: Notices;
  } = $props();

  const exporting = $derived(editing.export);
  const replaces = $derived(exporting.destination === "replace");
  const backups = $derived.by(() => {
    const [name, separator] = [editing.name, editing.path.at(-editing.name.length - 1) ?? "/"];
    const folder = editing.path.slice(0, -name.length);
    return [folder + ".quick-media-organizer", "batch-backups", ""].join(separator);
  });
  const ready = $derived(
    !exporting.running &&
      (replaces || exporting.name.trim() !== "") &&
      (exporting.destination !== "folder" || !!exporting.folder),
  );
  const presets = $derived(
    exporting.presets(locale).map(({ id, name }) => ({ value: id, label: name })),
  );

  const DESTINATIONS: { value: ExportDestination; label: string }[] = [
    { value: "sibling", label: "editor.sibling" },
    { value: "folder", label: "editor.folder" },
    { value: "replace", label: "editor.replace" },
  ];

  const fastHint = $derived.by(() => {
    const { fastEarly } = editing;
    if (fastEarly.length === 0) return t(locale, "editor.fastHint");
    const most = Math.max(...fastEarly.map(({ startMs, realMs }) => startMs - realMs));
    const seconds = new Intl.NumberFormat(locale, {
      minimumFractionDigits: 1,
      maximumFractionDigits: 1,
    }).format(most / 1000);
    return format(locale, fastEarly.length === 1 ? "editor.fastEarlyOne" : "editor.fastEarly", {
      count: fastEarly.length,
      seconds,
    });
  });

  const size = $derived.by(() => {
    if (exporting.estimating) return t(locale, "editor.estimating");
    const bytes = exporting.reencodes ? exporting.estimatedBytes : editing.finalBytes;
    return bytes === null
      ? t(locale, "editor.sizeUnknown")
      : format(locale, "editor.about", { size: formatSize(bytes) });
  });

  async function chooseFolder() {
    try {
      const folder = await invokeLogged<string | null>("pick_folder");
      if (folder) exporting.folder = folder;
    } catch (error) {
      notices.fail(error);
    }
  }

  function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!ready) return;
    if (!replaces) {
      void exporting.start();
      return;
    }
    notices.confirm = {
      message: format(locale, "editor.confirmReplace", { name: editing.name, path: backups }),
      confirmLabel: t(locale, "editor.confirmReplaceYes"),
      onConfirm: () => {
        notices.confirm = null;
        void exporting.start();
      },
    };
  }
</script>

<div class="modal-backdrop">
  <button
    type="button"
    class="modal-scrim"
    aria-label={t(locale, "common.close")}
    onclick={exporting.close}
  ></button>
  <div
    class="modal-card export-card"
    role="dialog"
    aria-modal="true"
    aria-labelledby="export-title"
    tabindex="-1"
  >
    <form onsubmit={submit}>
      <h2 id="export-title">{t(locale, "editor.exportTitle")}</h2>

      <div class="columns">
        <div class="column">
          <label class="field">
            <span class="legend">{t(locale, "editor.name")}</span>
            <input
              type="text"
              autocomplete="off"
              spellcheck="false"
              disabled={replaces}
              bind:value={
                () => (replaces ? editing.name : exporting.name), (name) => (exporting.name = name)
              }
              {@attach (input) => {
                input.focus();
                input.select();
              }}
            />
          </label>

          <fieldset>
            <legend class="legend">{t(locale, "editor.where")}</legend>
            {#each DESTINATIONS as { value, label } (value)}
              <label class="checkbox-row">
                <input
                  type="radio"
                  name="export-destination"
                  {value}
                  bind:group={exporting.destination}
                />
                <span>{t(locale, label)}</span>
              </label>
            {/each}
            {#if exporting.destination === "folder"}
              <div class="indented">
                <button type="button" class="ghost-btn small" onclick={chooseFolder}>
                  {t(locale, "editor.chooseFolder")}
                </button>
                <p class="option-hint">{exporting.folder ?? t(locale, "editor.noFolder")}</p>
              </div>
            {:else if replaces}
              <p class="option-hint indented">
                {format(locale, "editor.replaceHint", { path: backups })}
              </p>
            {/if}
          </fieldset>
        </div>

        <div class="column">
          <fieldset>
            <legend class="legend">{t(locale, "editor.how")}</legend>
            {#each [false, true] as exact (exact)}
              <label class="checkbox-row top">
                <input
                  type="radio"
                  name="export-cut"
                  checked={editing.exact === exact}
                  onchange={() => exporting.setExact(exact)}
                />
                <span>
                  {t(locale, exact ? "editor.exact" : "editor.fast")}
                  <small class="option-hint">
                    {exact ? t(locale, "editor.exactHint") : fastHint}
                  </small>
                </span>
              </label>
            {/each}
          </fieldset>

          <div class="compress">
            <label class="checkbox-row top">
              <input
                type="checkbox"
                checked={exporting.compress}
                onchange={(event) => exporting.setCompress(event.currentTarget.checked)}
              />
              <span>
                {t(locale, "editor.compress")}
                <small class="option-hint">{t(locale, "editor.compressHint")}</small>
              </span>
            </label>
            {#if exporting.compress}
              <div class="indented">
                <Select
                  value={exporting.presetId}
                  options={presets}
                  ariaLabel={t(locale, "editor.preset")}
                  onchange={(id) => exporting.setPreset(id)}
                />
              </div>
            {/if}
          </div>
        </div>
      </div>

      {#if exporting.error}
        <p class="error" role="alert">{translate(locale, exporting.error)}</p>
      {/if}

      <div class="footer">
        <p role="status">
          {format(locale, "editor.summary", { duration: formatClock(editing.finalMs), size })}
        </p>
        <button type="button" class="ghost-btn" onclick={exporting.close}>
          {t(locale, "common.cancel")}
        </button>
        <button type="submit" class="primary-btn" disabled={!ready}>
          {t(locale, replaces ? "editor.exportReplace" : "editor.exportNow")}
        </button>
      </div>
    </form>
  </div>
</div>

<style>
  .export-card {
    width: min(720px, 100%);
    /* The list of profiles opens over the edge. */
    overflow: visible;
  }

  h2 {
    margin: 0 0 1rem;
    font-size: 1.15rem;
  }

  .columns {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 1.75rem;
  }

  .column {
    display: flex;
    flex-direction: column;
    gap: 1.1rem;
  }

  .field {
    display: grid;
    gap: 0.4rem;
  }

  fieldset {
    display: grid;
    gap: 0.6rem;
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 0;
  }

  .legend {
    padding: 0;
    color: var(--muted);
    font-size: 0.8rem;
  }

  legend.legend {
    margin-bottom: 0.5rem;
  }

  .top {
    align-items: flex-start;
  }

  .top input {
    flex: none;
    margin-top: 0.2rem;
  }

  .option-hint {
    margin-bottom: 0;
    line-height: 1.4;
    overflow-wrap: anywhere;
  }

  .indented {
    margin: 0 0 0 1.5rem;
  }

  .compress .indented {
    margin-top: 0.6rem;
  }

  .small {
    padding: 0.4rem 0.9rem;
    font-size: 0.82rem;
  }

  .error {
    margin: 1rem 0 0;
    color: var(--danger);
    font-size: 0.85rem;
  }

  .footer {
    display: flex;
    align-items: center;
    gap: 0.6rem;
    margin-top: 1.4rem;
  }

  .footer p {
    margin: 0 auto 0 0;
    color: var(--muted);
    font-size: 0.88rem;
    font-variant-numeric: tabular-nums;
  }
</style>
