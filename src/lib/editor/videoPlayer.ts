import { untrack } from "svelte";
import type { Attachment } from "svelte/attachments";

import type { FramePlayer, TimelineEditor } from "./editor.svelte";

/// Drives a `<video>` from the timeline.
export class VideoPlayer implements FramePlayer {
  #video: HTMLVideoElement;
  #editor: TimelineEditor;
  #wantedMs: number | null = null;
  #frame = 0;
  #listeners = new AbortController();

  constructor(video: HTMLVideoElement, editor: TimelineEditor) {
    this.#video = video;
    this.#editor = editor;
    const { signal } = this.#listeners;
    video.addEventListener("seeked", () => this.#seek(), { signal });
    video.addEventListener("loadedmetadata", () => this.#seek(), { signal });
    video.addEventListener("ended", () => editor.playedTo(editor.durationMs), { signal });
    // Media keys, or the system, may pause it behind the timeline's back.
    video.addEventListener(
      "pause",
      () => {
        if (editor.rate <= 0 || !video.paused || video.ended) return;
        cancelAnimationFrame(this.#frame);
        editor.stopped();
      },
      { signal },
    );
  }

  /// While a seek is under way only the latest request is kept: a drag asks
  /// for far more frames than a long video can decode.
  show(ms: number) {
    this.#wantedMs = ms;
    this.#seek();
  }

  play(rate: number) {
    cancelAnimationFrame(this.#frame);
    if (rate > 0) this.#playForward(rate);
    else this.#playBackward(rate);
  }

  pause() {
    cancelAnimationFrame(this.#frame);
    this.#video.pause();
  }

  destroy() {
    this.pause();
    this.#listeners.abort();
  }

  #seek() {
    const video = this.#video;
    if (this.#wantedMs === null || video.seeking || video.readyState < 1) return;
    // The middle of the frame: its exact start may round to the previous one.
    const seconds = (this.#wantedMs + 500 / this.#editor.fps) / 1000;
    this.#wantedMs = null;
    if (Math.abs(video.currentTime - seconds) > 0.0005) video.currentTime = seconds;
  }

  #playForward(rate: number) {
    const video = this.#video;
    video.playbackRate = rate;
    video.play().catch((error: unknown) => {
      // Interrupted by a later pause, which already updated the timeline.
      if (error instanceof DOMException && error.name === "AbortError") return;
      cancelAnimationFrame(this.#frame);
      this.#editor.stopped();
    });
    const follow = () => {
      this.#frame = requestAnimationFrame(follow);
      if (!video.seeking && this.#wantedMs === null) this.#editor.playedTo(video.currentTime * 1000);
    };
    this.#frame = requestAnimationFrame(follow);
  }

  /// Browsers cannot play backwards, so it seeks as fast as the video allows.
  #playBackward(rate: number) {
    this.#video.pause();
    let position = this.#editor.playheadMs;
    let last = performance.now();
    const follow = (now: number) => {
      this.#frame = requestAnimationFrame(follow);
      position = Math.max(0, position + (now - last) * rate);
      last = now;
      this.show(position);
      this.#editor.playedTo(position);
    };
    this.#frame = requestAnimationFrame(follow);
  }
}

/// `<video {@attach timelineVideo(editor)}>`
export function timelineVideo(editor: TimelineEditor): Attachment<HTMLVideoElement> {
  return (video) =>
    // Connecting shows the playhead's frame. Tracked, that read would connect
    // again every time the playhead moves.
    untrack(() => {
      const player = new VideoPlayer(video, editor);
      const disconnect = editor.connect(player);
      return () => {
        disconnect();
        player.destroy();
      };
    });
}
