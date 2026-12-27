import { untrack } from "svelte";
import { SvelteMap } from "svelte/reactivity";

import { ClipEditor } from "../editor/clipEditor.svelte";
import { CLIP_NAMES, clipsDuration, type Clips } from "../editor/clips";
import { TimelineEditor } from "../editor/editor.svelte";
import { duration, fastDuration, fastStarts, joinTouching } from "../editor/fastCut";
import type { Range, Segments } from "../editor/segments";
import { invokeLogged } from "../errorReporter";
import { VideoPreview } from "../preview/videoPreview.svelte";
import type { EditMode, KeepRange, MediaProbe, OpenedEdit, VideoEdit } from "../types";
import { VideoExport } from "./videoExport.svelte";
import type { Jobs } from "./jobs.svelte";

export interface EditorEntry {
  /// Where the video was on the screen it comes from.
  atMs?: number;
  /// Marked in the trim panel.
  keep?: Range | null;
  /// The previous version of this video was replaced by an export just now.
  replaced?: boolean;
}

/// `clipsMoved`: the video was replaced by its cuts, and the clips are still
/// those of the original.
export type EditorNotice = "recovered" | "changed" | "replaced" | "clipsMoved";

/// What is saved, to tell what has to be saved again.
interface Work {
  kept: Segments;
  exact: boolean;
  mode: EditMode;
  clips: Clips;
  template: string;
}

const toRange = ({ start_ms, end_ms, name }: KeepRange) => ({
  startMs: start_ms,
  endMs: end_ms,
  name,
});

/// One video open in the editor. Either parts of it are removed or clips are
/// taken out of it. Both kinds of work are kept, whichever is on screen. Every
/// cut is saved as soon as it is made, so
/// that leaving, closing the app or losing power never costs more than what
/// was being done at that moment.
///
/// Call `follow` from an effect, and `close` when it is no longer on screen.
export class VideoEditing {
  readonly path: string;
  readonly name: string;
  readonly preview: VideoPreview;
  readonly export: VideoExport;

  /// Missing until its length is known.
  timeline = $state.raw<TimelineEditor | null>(null);
  /// Over the same timeline.
  clips = $state.raw<ClipEditor | null>(null);
  #mode = $state<EditMode>("parts");
  media = $state.raw<MediaProbe | null>(null);
  /// Why it cannot be edited, as a message key.
  problem = $state<string | null>(null);
  notice = $state<EditorNotice | null>(null);
  /// Why the cuts that it had could not be read, as a message key. Nothing is
  /// saved over them.
  openProblem = $state<string | null>(null);
  /// Re-encode, so that parts start exactly where they were marked.
  exact = $state(false);
  saveState = $state<"none" | "saving" | "saved" | "failed">("none");
  /// Handle to the mounted view, null while it is not on screen.
  root = $state<HTMLElement | null>(null);

  /// The keyframe before each time a part starts at.
  #keyframes = new SvelteMap<number, number>();
  #asked = new Set<number>();
  #asking = false;

  readonly parts: readonly Range[] = $derived(this.timeline?.segments ?? []);
  /// Parts that a fast cut would start earlier than asked.
  readonly fastEarly = $derived(fastStarts(this.parts, this.#keyframes));
  /// Same, for the kind of cut that is chosen.
  readonly early = $derived(this.exact ? [] : this.fastEarly);
  readonly clipping = $derived(this.#mode === "clips");
  /// Same, for each clip.
  readonly earlyClips = $derived(this.exact ? [] : this.#earlyOf(this.clips?.list ?? []));
  /// Same, of what is going to be exported with a fast cut.
  readonly fastEarlyExport = $derived.by(() =>
    this.clipping ? this.#earlyOf(this.export.chosenClips) : this.fastEarly,
  );
  readonly finalMs = $derived.by(() => {
    const keyframes = this.exact ? null : this.#keyframes;
    if (this.clipping) return clipsDuration(this.export.chosenClips, this.export.joins, keyframes);
    return keyframes ? fastDuration(this.parts, keyframes) : duration(this.parts);
  });
  /// Of a fast cut, which keeps the quality and so the size of each second.
  /// Null if it goes without sound and nobody knows how much that takes.
  readonly finalBytes = $derived.by(() => {
    if (!this.media) return 0;
    const { audio_bit_rate, duration_ms, size_bytes } = this.media;
    if (!this.export.dropsAudio) return (size_bytes * this.finalMs) / Math.max(1, duration_ms);
    if (!audio_bit_rate) return null;
    const audioBytes = (audio_bit_rate / 8) * (duration_ms / 1000);
    return (Math.max(0, size_bytes - audioBytes) * this.finalMs) / Math.max(1, duration_ms);
  });
  /// Something is removed, and something is left. Or there are clips.
  readonly hasCuts = $derived.by(() => {
    if (this.clipping) return !!this.clips?.list.length;
    const total = duration(this.parts);
    return !!this.timeline && total > 0 && total < this.timeline.durationMs;
  });
  readonly hasSound = $derived(!!this.media?.audio_codec);
  /// Whole, a video can still go without its sound.
  readonly canExport = $derived.by(
    () => this.hasCuts || (!this.clipping && this.hasSound && duration(this.parts) > 0),
  );

  #version = "";
  #closed = false;
  #saved: Work | null = null;
  #exported = false;
  #next: { edit: VideoEdit | null } | null = null;
  #saving: Promise<void> | null = null;

  constructor(
    path: string,
    entry: EditorEntry,
    jobs: Jobs,
    onReplaced: (path: string) => void,
  ) {
    this.path = path;
    this.name = path.split(/[\\/]/).pop() ?? path;
    // Not waiting for anything else: the picture comes first. The browser
    // remembers what it played, and the video may be another by now.
    this.preview = new VideoPreview(path, String(Date.now()));
    this.export = new VideoExport(this, jobs, onReplaced);
    void this.#open(entry);
  }

  async #open(entry: EditorEntry) {
    const [opened, media] = await Promise.all([
      invokeLogged<OpenedEdit>("open_video_edit", { path: this.path }).catch((error) => {
        this.openProblem = String(error);
        this.saveState = "failed";
        return null;
      }),
      invokeLogged<MediaProbe>("probe_media", { path: this.path }).catch(() => null),
    ]);
    if (this.#closed) return;
    if (!media || media.duration_ms <= 0) {
      this.problem = "editor.unreadable";
      return;
    }

    const edit = opened?.edit ?? null;
    // The cuts are already made in this video. The clips are not.
    const usedUp = !!edit?.exported && !!opened?.changed;
    const timeline = new TimelineEditor({
      durationMs: media.duration_ms,
      fps: media.fps > 0 ? media.fps : 30,
      segments: usedUp
        ? undefined
        : edit?.keep.map(({ start_ms, end_ms }) => ({ startMs: start_ms, endMs: end_ms })),
    });
    const clips = new ClipEditor(timeline, {
      video: this.name.replace(/\.[^.]+$/, ""),
      clips: edit?.clips?.map(toRange),
      template: edit?.clip_names,
    });
    this.#version = opened?.version ?? "";
    this.exact = edit?.exact ?? false;
    this.#exported = !usedUp && !!edit?.exported;
    // What is marked in the trim panel is a part to keep.
    this.#mode = (!entry.keep && edit?.mode) || "parts";
    if (edit) {
      this.notice = usedUp ? "clipsMoved" : opened?.changed ? "changed" : "recovered";
      if (this.saveState !== "failed") this.saveState = "saved";
    } else if (entry.replaced) {
      this.notice = "replaced";
    }
    this.#saved = this.#work(timeline, clips);
    timeline.seek((usedUp ? null : edit?.playhead_ms) ?? entry.atMs ?? 0);
    if (entry.keep) timeline.keepOnly(entry.keep);
    this.media = media;
    this.clips = clips;
    this.timeline = timeline;
  }

  get mode(): EditMode {
    return this.#mode;
  }

  /// The work of the other mode stays as it is.
  setMode = (mode: EditMode) => {
    if (mode === this.#mode) return;
    this.timeline?.pause();
    this.timeline?.clearMarks();
    this.#mode = mode;
  };

  #earlyOf(clips: Clips) {
    return clips.flatMap((clip) => fastStarts([clip], this.#keyframes));
  }

  #work(timeline: TimelineEditor, clips: ClipEditor): Work {
    return {
      kept: timeline.kept,
      exact: this.exact,
      mode: this.#mode,
      clips: clips.kept,
      template: clips.template,
    };
  }

  /// Saves what changed and finds out where its parts will really start.
  follow() {
    const { timeline, clips } = this;
    if (!timeline || !clips) return;
    const work = this.#work(timeline, clips);
    // The rest reads and writes much more, and none of it is a new cut.
    untrack(() => this.#onChange(work));
  }

  #onChange(work: Work) {
    const saved = this.#saved;
    if (!saved) return;
    const changed = (Object.keys(work) as (keyof Work)[]).some((key) => work[key] !== saved[key]);
    if (changed) {
      this.#saved = work;
      if (work.kept !== saved.kept || work.exact !== saved.exact) this.#exported = false;
      void this.save();
    }
    void this.#findKeyframes(
      [...joinTouching(work.kept), ...work.clips].map(({ startMs }) => startMs),
    );
  }

  /// Pictures and sound for the timeline, once the video itself can be seen:
  /// they would take the disk and the processor from it.
  decorate = async () => {
    try {
      await this.preview.loadStrip();
      await this.preview.loadWaveform();
    } catch {
      // Already in the log, and the timeline works without them.
    }
  };

  /// The changes it was warned about are fine.
  dismissNotice = () => {
    // From here on these cuts belong to the video as it is now.
    if (this.#asks) void this.save();
    this.notice = null;
  };

  /// The notice is a question, and has to be answered.
  get #asks(): boolean {
    return this.notice === "changed" || this.notice === "clipsMoved";
  }

  toggleResult = () => {
    if (this.timeline?.showingResult) this.timeline.pause();
    else if (this.clipping) this.clips?.playAll();
    else this.timeline?.playResult();
  };

  /// Only in the mode that is on screen, or in the one of the notice.
  startOver = () => {
    if (this.clipping || this.notice === "clipsMoved") this.clips?.startOver();
    else this.timeline?.startOver();
    this.notice = null;
  };

  /// The video is not the one that was opened. The cuts may not fit it.
  videoChanged(version: string) {
    this.#version = version;
    this.notice = "changed";
  }

  get version(): string {
    return this.#version;
  }

  markExported(exported: boolean) {
    if (this.#exported === exported) return;
    this.#exported = exported;
    void this.save();
  }

  /// One at a time, and always the latest: two at once could end in any order.
  save = (): Promise<void> => {
    this.#next = { edit: this.#edit() };
    this.#saving ??= this.#saveAll().finally(() => (this.#saving = null));
    return this.#saving;
  };

  async #saveAll() {
    while (this.#next) {
      const { edit } = this.#next;
      this.#next = null;
      this.saveState = "saving";
      try {
        // Without a version nobody would know what the cuts belong to.
        if (!this.#version) await this.#findVersion();
        await invokeLogged("save_video_edit", { path: this.path, version: this.#version, edit });
        this.saveState = edit ? "saved" : "none";
      } catch {
        // Said next to the name of the video, for as long as it is true.
        this.saveState = "failed";
      }
    }
  }

  async #findVersion() {
    this.#version = (await invokeLogged<OpenedEdit>("open_video_edit", { path: this.path })).version;
  }

  #edit(): VideoEdit | null {
    const { timeline, clips } = this;
    if (!timeline || !clips || (timeline.untouched && clips.empty)) return null;
    return {
      keep: timeline.kept.map(({ startMs, endMs }) => ({ start_ms: startMs, end_ms: endMs })),
      playhead_ms: timeline.playheadMs,
      exact: this.exact,
      exported: this.#exported,
      mode: this.#mode,
      clips: clips.kept.map(({ startMs, endMs, name }) => ({
        start_ms: startMs,
        end_ms: endMs,
        name: name ?? null,
      })),
      clip_names: clips.template === CLIP_NAMES ? null : clips.template,
    };
  }

  async #findKeyframes(starts: number[]) {
    for (const ms of starts) if (ms > 0 && !this.#keyframes.has(ms)) this.#asked.add(ms);
    if (this.#asking) return;
    this.#asking = true;
    // One by one: each is a quick look at the file, next to the player's.
    for (const ms of this.#asked) {
      this.#asked.delete(ms);
      try {
        const args = { path: this.path, atMs: ms };
        this.#keyframes.set(ms, await invokeLogged<number>("keyframe_before", args));
      } catch {
        // In the log. Without it, only the warning is missing.
      }
      if (this.#closed) break;
    }
    this.#asking = false;
    if (this.timeline) this.timeline.keyframes = [...new Set(this.#keyframes.values())].sort((a, b) => a - b);
  }

  /// Saves where it was. False if that would lose cuts.
  async leave(): Promise<boolean> {
    this.timeline?.pause();
    // Unanswered, the question about the video that changed has to come back.
    if (!this.#asks && this.#edit()) await this.save();
    else await this.#saving;
    return this.saveState !== "failed" || !this.#edit();
  }

  close() {
    this.#closed = true;
    this.preview.close();
  }
}
