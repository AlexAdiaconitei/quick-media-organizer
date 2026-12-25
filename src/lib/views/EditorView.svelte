<script lang="ts">
  import { openPath } from "@tauri-apps/plugin-opener";

  import ClipList from "../components/editor/ClipList.svelte";
  import ExportDialog from "../components/editor/ExportDialog.svelte";
  import ExportStatus from "../components/editor/ExportStatus.svelte";
  import ModeSwitch from "../components/editor/ModeSwitch.svelte";
  import PartList from "../components/editor/PartList.svelte";
  import ResultSummary from "../components/editor/ResultSummary.svelte";
  import Timeline from "../components/timeline/Timeline.svelte";
  import Icon from "../components/Icon.svelte";
  import JobsButton from "../components/JobsButton.svelte";
  import VideoPreviewStatus from "../components/VideoPreviewStatus.svelte";
  import { segmentAt } from "../editor/segments";
  import { timelineVideo } from "../editor/videoPlayer";
  import { format, t, translate } from "../i18n";
  import { getApp } from "../state/app.svelte";
  import type { VideoEditing } from "../state/videoEditing.svelte";
  import { modLabel } from "../shortcuts";

  let { editing }: { editing: VideoEditing } = $props();

  const app = getApp();
  const { notices, preferences } = app;

  const locale = $derived(preferences.locale);
  const timeline = $derived(editing.timeline);
  const preview = $derived(editing.preview);
  const drive = $derived(timeline && timelineVideo(timeline));
  const clips = $derived(editing.clipping ? editing.clips : null);
  const onRemoved = $derived(!!timeline && !clips && !segmentAt(timeline.segments, timeline.playheadMs));

  // The pictures of the timeline wait for the video itself.
  let decorated = false;
  function handleFirstFrame() {
    if (decorated) return;
    decorated = true;
    void editing.decorate();
  }

  $effect(() => editing.follow());

  const noticeText = $derived.by(() => {
    if (editing.notice === "clipsMoved") return "clips.moved";
    return clips && editing.notice === "recovered" ? "clips.recovered" : `editor.${editing.notice}`;
  });

  const focusEditor = () => editing.root?.focus({ preventScroll: true });
  /// A click must not take the keyboard away from the editor.
  const keepFocus = (event: MouseEvent) => event.preventDefault();

  const openOutside = () =>
    openPath(editing.path).catch((error: unknown) => notices.fail(error));
</script>

<main
  class="editor"
  tabindex="-1"
  aria-label={t(locale, "editor.title")}
  bind:this={editing.root}
  {@attach (root) => root.focus()}
>
  <header>
    <button
      type="button"
      class="icon-btn"
      aria-label={t(locale, "editor.back")}
      title={t(locale, "editor.backHint")}
      onclick={() => void app.leaveEditor()}
    >
      <Icon name="back" />
    </button>
    <h1 title={editing.path}>{editing.name}</h1>
    <p class={["save-state", { failed: editing.saveState === "failed" }]} role="status">
      {#if editing.saveState === "failed"}
        <Icon name="alert" size={16} />
        {t(locale, "editor.saveFailed")}
        <button type="button" class="ghost-btn small" onclick={editing.save}>
          {t(locale, "editor.saveRetry")}
        </button>
      {:else if editing.saveState !== "none"}
        {#if editing.saveState === "saving"}
          {t(locale, "editor.saving")}
        {:else}
          <Icon name="check" size={16} />
          {t(locale, clips ? "clips.saved" : "editor.saved")}
        {/if}
      {/if}
    </p>
    <JobsButton />
    <button
      type="button"
      class="icon-btn"
      aria-label={t(locale, "editor.sound")}
      title={t(locale, "editor.sound")}
      aria-pressed={preferences.videoWithSound}
      onmousedown={keepFocus}
      onclick={() => (preferences.videoWithSound = !preferences.videoWithSound)}
    >
      <span class={["swap", { on: preferences.videoWithSound }]}>
        <Icon name="mute" />
        <Icon name="sound" />
      </span>
    </button>
    <button
      type="button"
      class="ghost-btn"
      title="{t(locale, clips ? 'clips.playAllHint' : 'editor.resultHint')} (P)"
      disabled={!editing.canExport}
      onmousedown={keepFocus}
      onclick={editing.toggleResult}
    >
      <span class={["swap", { on: timeline?.showingResult }]}>
        <Icon name="play" />
        <Icon name="stop" />
      </span>
      {#if timeline?.showingResult}
        {t(locale, "editor.stopResult")}
      {:else}
        {t(locale, clips ? "clips.playAll" : "editor.seeResult")}
      {/if}
    </button>
    <button
      type="button"
      class="primary-btn"
      title="{t(locale, 'editor.export')} ({modLabel('E')})"
      disabled={!editing.canExport || editing.export.running}
      onclick={editing.export.show}
    >
      <Icon name="export" />
      {t(locale, "editor.export")}
    </button>
  </header>

  {#if editing.openProblem}
    <div class="notice" role="alert">
      <Icon name="alert" />
      <p>{translate(locale, editing.openProblem)}</p>
    </div>
  {:else if editing.notice}
    <div class="notice" role="status">
      <Icon name="info" />
      <p>{t(locale, noticeText)}</p>
      {#if editing.notice !== "replaced"}
        <button type="button" class="ghost-btn small" onclick={editing.startOver}>
          {t(locale, editing.notice === "clipsMoved" ? "clips.discard" : "editor.startOver")}
        </button>
      {/if}
      <button type="button" class="ghost-btn small" onclick={editing.dismissNotice}>
        {t(
          locale,
          editing.notice === "changed" || editing.notice === "clipsMoved"
            ? "editor.keepCuts"
            : "editor.dismiss",
        )}
      </button>
    </div>
  {/if}

  <div class="stage">
    <div class="screen">
      {#if preview.url}
        <video
          class={{ removed: onRemoved }}
          src={preview.url}
          poster={preview.posterUrl}
          muted={!preferences.videoWithSound}
          preload="auto"
          playsinline
          onloadeddata={handleFirstFrame}
          {@attach preview.connect}
          {@attach drive}
        ></video>
      {/if}
      <VideoPreviewStatus {locale} {preview} name={editing.name} onOpenExternal={openOutside} />
      {#if clips?.playing}
        <p class="tag">
          {format(locale, "clips.playing", { number: clips.list.indexOf(clips.playing) + 1 })}
        </p>
      {:else if timeline?.showingResult}
        <p class="tag">{t(locale, "editor.showingResult")}</p>
      {:else if onRemoved}
        <p class="tag">{t(locale, "editor.removedHere")}</p>
      {/if}
    </div>

    <aside>
      {#if timeline}
        <ModeSwitch {locale} {editing} />
        {#if clips}
          <ClipList {locale} {clips} early={editing.earlyClips} onDone={focusEditor} />
        {:else}
          <ResultSummary {locale} {editing} />
          <div class="parts">
            <PartList {locale} editor={timeline} early={editing.early} onDone={focusEditor} />
          </div>
        {/if}
      {:else}
        <p class="wait" role="status">{t(locale, editing.problem ?? "editor.loading")}</p>
      {/if}
      <ExportStatus {locale} exporting={editing.export} onError={(error) => notices.fail(error)} />
    </aside>
  </div>

  {#if timeline}
    <Timeline
      {locale}
      editor={timeline}
      {clips}
      frames={preview.strip}
      sound={preview.waveform}
      leadIns={editing.early}
      summary={false}
    />
  {/if}
</main>

{#if editing.export.open}
  <ExportDialog {locale} {editing} {notices} />
{/if}

<style>
  .editor {
    --time-field-width: 6.8rem;
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .editor:focus {
    outline: none;
  }

  /* Its keys work from anywhere in it: the ring is around the picture. */
  .editor:focus-visible .screen {
    outline: 2px solid var(--focus);
    outline-offset: -2px;
  }

  header {
    flex: none;
    display: flex;
    align-items: center;
    gap: 8px;
    height: var(--header-h);
    padding: 0 12px;
    border-bottom: 1px solid var(--border);
  }

  header button {
    flex: none;
  }

  h1 {
    min-width: 0;
    margin: 0;
    overflow: hidden;
    font-size: var(--size-md);
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .save-state {
    display: flex;
    flex: 1 0 auto;
    align-items: center;
    gap: 6px;
    margin: 0;
    color: var(--muted);
    font-size: var(--size-sm);
  }

  .save-state.failed {
    color: var(--danger);
  }

  .notice {
    flex: none;
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 44px;
    padding: 4px 16px;
    background: var(--surface);
    font-size: var(--size-sm);
  }

  .notice p {
    margin: 0 auto 0 0;
  }

  .notice button {
    flex: none;
  }

  .stage {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: minmax(0, 1fr) clamp(320px, 28vw, 360px);
  }

  .screen {
    position: relative;
    min-height: 0;
    display: grid;
    place-items: center;
    background: var(--preview-bg);
    overflow: hidden;
  }

  video {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: contain;
  }

  video.removed {
    opacity: 0.45;
  }

  .tag {
    position: absolute;
    bottom: 0.6rem;
    left: 0.75rem;
    margin: 0;
    padding: 4px 12px;
    border-radius: var(--radius-sm);
    background: var(--veil);
    font-size: var(--size-sm);
    pointer-events: none;
  }

  aside {
    min-height: 0;
    display: flex;
    flex-direction: column;
    border-left: 1px solid var(--border);
    background: var(--bg-elevated);
  }

  .parts {
    flex: 1;
    min-height: 0;
    padding-top: 6px;
    overflow-y: auto;
  }

  .wait {
    flex: 1;
    margin: 16px;
    color: var(--muted);
    font-size: var(--size-md);
  }
</style>
