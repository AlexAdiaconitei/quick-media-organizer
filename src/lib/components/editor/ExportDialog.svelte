<script lang="ts">
  import Dialog from "../Dialog.svelte";
  import Icon from "../Icon.svelte";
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
  const clipping = $derived(editing.clipping);
  const replaces = $derived(!clipping && exporting.destination === "replace");
  const count = $derived(exporting.chosenClips.length);
  const hasName = $derived(
    clipping
      ? count > 0 && (!exporting.joins || exporting.joinedName.trim() !== "")
      : exporting.name.trim() !== "",
  );
  const ready = $derived(
    !exporting.running &&
      (editing.hasCuts || exporting.dropsAudio) &&
      // Nothing is replaced without saying where the original goes.
      (replaces ? !!exporting.backupFolder : hasName) &&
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
  /// Clips never take the place of the video they come from.
  const destinations = $derived(
    DESTINATIONS.filter(({ value }) => !clipping || value !== "replace"),
  );

  /// Those whose file will not be called as they are.
  const changedNames = $derived(exporting.clipNames.filter(({ problem }) => problem));
  const names = $derived.by(() => {
    const first = exporting.clipNames[0]?.file ?? "";
    const last = exporting.clipNames.at(-1)?.file ?? "";
    return exporting.clipNames.length === 1
      ? format(locale, "clips.willBeOne", { first })
      : format(locale, "clips.willBe", { first, last });
  });

  $effect(() => exporting.checkNames());

  const fastHint = $derived.by(() => {
    const early = editing.fastEarlyExport;
    if (early.length === 0) return t(locale, "editor.fastHint");
    const most = Math.max(...early.map(({ startMs, realMs }) => startMs - realMs));
    const seconds = new Intl.NumberFormat(locale, {
      minimumFractionDigits: 1,
      maximumFractionDigits: 1,
    }).format(most / 1000);
    const texts = clipping ? "clips" : "editor";
    return format(locale, `${texts}.${early.length === 1 ? "fastEarlyOne" : "fastEarly"}`, {
      count: early.length,
      seconds,
    });
  });

  const soundHint = $derived.by(() => {
    if (!editing.hasSound) return "editor.noSound";
    return editing.hasCuts ? "editor.withoutSoundHint" : "editor.withoutSoundWhole";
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

  /// The dialog starts on what it asks first.
  function focusIfChosen(input: HTMLInputElement) {
    if (input.checked) input.focus();
  }

  function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!ready) return;
    if (!replaces) {
      void exporting.start();
      return;
    }
    notices.confirm = {
      message: format(locale, "editor.confirmReplace", {
        name: editing.name,
        path: exporting.backupFolder ?? "",
      }),
      confirmLabel: t(locale, "editor.confirmReplaceYes"),
      onConfirm: () => {
        notices.confirm = null;
        void exporting.start();
      },
    };
  }
</script>

<Dialog labelledby="export-title" class="export-card" onClose={exporting.close}>
  <form onsubmit={submit}>
    <h2 id="export-title">{t(locale, clipping ? "clips.exportTitle" : "editor.exportTitle")}</h2>

    <div class="columns">
      <div class="column">
        {#if clipping}
          <fieldset>
            <legend class="legend">{t(locale, "clips.what")}</legend>
            {#each [false, true] as onlyChecked (onlyChecked)}
              {@const total = editing.clips?.[onlyChecked ? "checked" : "list"].length ?? 0}
              <label class="checkbox-row">
                <input
                  type="radio"
                  name="export-clips"
                  value={onlyChecked}
                  disabled={total === 0}
                  bind:group={exporting.onlyChecked}
                  {@attach focusIfChosen}
                />
                <span>
                  {format(locale, onlyChecked ? "clips.checked" : "clips.all", { count: total })}
                </span>
              </label>
            {/each}
          </fieldset>
          <fieldset>
            <legend class="legend">{t(locale, "clips.as")}</legend>
            {#each [false, true] as joins (joins)}
              <label class="checkbox-row">
                <input
                  type="radio"
                  name="export-output"
                  value={joins}
                  bind:group={exporting.joins}
                />
                <span>{t(locale, joins ? "clips.joined" : "clips.separate")}</span>
              </label>
            {/each}
            {#if exporting.joins}
              <input
                type="text"
                class="indented"
                autocomplete="off"
                spellcheck="false"
                aria-label={t(locale, "editor.name")}
                bind:value={exporting.joinedName}
              />
            {/if}
          </fieldset>
        {:else}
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
        {/if}

        <fieldset>
          <legend class="legend">{t(locale, "editor.where")}</legend>
          {#each destinations as { value, label } (value)}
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
                <Icon name="folder" size={16} />
                {t(locale, "editor.chooseFolder")}
              </button>
              <p class="option-hint">{exporting.folder ?? t(locale, "editor.noFolder")}</p>
            </div>
          {:else if replaces && exporting.backupFolder}
            <p class="option-hint indented">
              {format(locale, "editor.replaceHint", { path: exporting.backupFolder })}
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

        <label class="checkbox-row top">
          <input
            type="checkbox"
            disabled={!editing.hasSound}
            checked={exporting.dropsAudio}
            onchange={(event) => exporting.setWithoutSound(event.currentTarget.checked)}
          />
          <span>
            {t(locale, "editor.withoutSound")}
            <small class="option-hint">{t(locale, soundHint)}</small>
          </span>
        </label>
      </div>
    </div>

    {#if clipping && exporting.clipNames.length > 0}
      <div class="names" role="status">
        <p>{names}</p>
        {#if changedNames.length > 0}
          <p class="warning">{t(locale, "clips.changedNames")}</p>
          <ul>
            {#each exporting.clipNames as { file, problem, wanted }, index (index)}
              {#if problem}
                <li>{format(locale, `clips.${problem}`, { wanted })} → {file}</li>
              {/if}
            {/each}
          </ul>
        {/if}
      </div>
    {/if}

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
        <Icon name="export" />
        {t(locale, replaces ? "editor.exportReplace" : "editor.exportNow")}
      </button>
    </div>
  </form>
</Dialog>

<style>
  .columns {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 28px;
  }

  .column {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .field {
    display: grid;
    gap: 6px;
  }

  fieldset {
    display: grid;
    gap: 8px;
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 0;
  }

  .legend {
    padding: 0;
    color: var(--muted);
    font-size: var(--size-sm);
  }

  legend.legend {
    margin-bottom: 8px;
  }

  .top {
    align-items: flex-start;
  }

  .top input {
    flex: none;
    margin-top: 4px;
  }

  .option-hint {
    margin-bottom: 0;
    line-height: 1.4;
    overflow-wrap: anywhere;
  }

  .indented {
    margin: 0 0 0 24px;
  }

  .compress .indented {
    margin-top: 8px;
  }

  .names {
    max-height: 7rem;
    margin-top: 16px;
    overflow-y: auto;
    color: var(--muted);
    font-size: var(--size-sm);
    line-height: 1.5;
    overflow-wrap: anywhere;
  }

  .names p,
  .names ul {
    margin: 0;
  }

  .names ul {
    padding-left: 20px;
  }

  .names .warning {
    color: var(--text);
  }

  .error {
    margin: 16px 0 0;
    color: var(--danger);
    font-size: var(--size-md);
  }

  .footer {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 24px;
  }

  .footer p {
    margin: 0 auto 0 0;
    color: var(--muted);
    font-size: var(--size-md);
    font-variant-numeric: tabular-nums;
  }
</style>
