import { untrack } from "svelte";
import { SvelteMap } from "svelte/reactivity";

import { TimelineEditor } from "../editor/editor.svelte";
import { duration, fastDuration, fastStarts, joinTouching } from "../editor/fastCut";
import type { Range, Segments } from "../editor/segments";
import { invokeLogged } from "../errorReporter";
import { VideoPreview } from "../preview/videoPreview.svelte";
import type { MediaProbe, OpenedEdit, VideoEdit } from "../types";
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

export type EditorNotice = "recovered" | "changed" | "replaced";

/// One video open in the editor. Every cut is saved as soon as it is made, so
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
  readonly finalMs = $derived(
    this.exact ? duration(this.parts) : fastDuration(this.parts, this.#keyframes),
  );
  /// Of a fast cut, which keeps the quality and so the size of each second.
  readonly finalBytes = $derived(
    this.media ? (this.media.size_bytes * this.finalMs) / Math.max(1, this.media.duration_ms) : 0,
  );
  /// Something is removed, and something is left.
  readonly canExport = $derived.by(() => {
    const total = duration(this.parts);
    return !!this.timeline && total > 0 && total < this.timeline.durationMs;
  });

  #version = "";
  #closed = false;
  /// What is saved, to tell what has to be saved again.
  #saved: { kept: unknown; exact: boolean } | null = null;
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
    const timeline = new TimelineEditor({
      durationMs: media.duration_ms,
      fps: media.fps > 0 ? media.fps : 30,
      segments: edit?.keep.map(({ start_ms, end_ms }) => ({ startMs: start_ms, endMs: end_ms })),
    });
    this.#version = opened?.version ?? "";
    this.exact = edit?.exact ?? false;
    this.#exported = edit?.exported ?? false;
    if (edit) {
      this.notice = opened?.changed ? "changed" : "recovered";
      if (this.saveState !== "failed") this.saveState = "saved";
    } else if (entry.replaced) {
      this.notice = "replaced";
    }
    this.#saved = { kept: timeline.kept, exact: this.exact };
    timeline.seek(edit?.playhead_ms ?? entry.atMs ?? 0);
    if (entry.keep) timeline.keepOnly(entry.keep);
    this.media = media;
    this.timeline = timeline;
  }

  /// Saves what changed and finds out where its parts will really start.
  follow() {
    const { timeline, exact } = this;
    const kept = timeline?.kept;
    // The rest reads and writes much more, and none of it is a new cut.
    if (kept) untrack(() => this.#onChange(kept, exact));
  }

  #onChange(kept: Segments, exact: boolean) {
    if (!this.#saved) return;
    if (kept !== this.#saved.kept || exact !== this.#saved.exact) {
      this.#saved = { kept, exact };
      this.#exported = false;
      void this.save();
    }
    void this.#findKeyframes(joinTouching(kept).map(({ startMs }) => startMs));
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
    if (this.notice === "changed") void this.save();
    this.notice = null;
  };

  toggleResult = () => {
    if (this.timeline?.showingResult) this.timeline.pause();
    else this.timeline?.playResult();
  };

  startOver = () => {
    this.timeline?.startOver();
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
    const { timeline } = this;
    if (!timeline || timeline.untouched) return null;
    return {
      keep: timeline.kept.map(({ startMs, endMs }) => ({ start_ms: startMs, end_ms: endMs })),
      playhead_ms: timeline.playheadMs,
      exact: this.exact,
      exported: this.#exported,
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
    if (this.notice !== "changed" && !this.timeline?.untouched) await this.save();
    else await this.#saving;
    return this.saveState !== "failed" || !this.timeline || this.timeline.untouched;
  }

  close() {
    this.#closed = true;
    this.preview.close();
  }
}
