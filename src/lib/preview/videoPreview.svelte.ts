import { convertFileSrc } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

import type { TimelineFrame, TimelineSound } from "../editor/backdrop";
import { invokeLogged, reportError } from "../errorReporter";
import type { VideoPreviewInfo, VideoPreviewMode } from "../types";
import { PiecePlayer } from "./piecePlayer";
import { madeShare, type LightStatus } from "./pieces";

export type PreviewFailure = "noFfmpeg" | "noSpace" | "unreadable" | "cancelled";

type PreviewUpdate = { id: string } & (
  | { state: "poster"; path: string }
  | { state: "copying"; progress: number }
  | { state: "copied"; path: string }
  | { state: "light"; light: LightStatus; making: boolean }
  | { state: "failed"; reason: PreviewFailure }
);

/// Depends on what the system has installed, so only the webview knows.
const playsHevc = () =>
  document.createElement("video").canPlayType('video/mp4; codecs="hvc1.1.6.L120.90"') !== "";

/// One video on screen: what its element has to play, and what is being made
/// so that it can. There is one at a time in the whole window; opening another
/// stops everything the previous one had pending.
///
/// ```svelte
/// const preview = new VideoPreview(path, version);   // in an effect
/// <video src={preview.url} {@attach preview.connect} />
/// preview.close();
/// ```
export class VideoPreview {
  readonly id = crypto.randomUUID();
  readonly path: string;
  /// Different when the content changes under the same path: the browser
  /// remembers what it has played.
  #version: string;

  /// Which version is on screen, or being made.
  mode = $state<VideoPreviewMode>("native");
  /// What to give the `<video>`; null while there is nothing to play.
  url = $state<string | null>(null);
  posterUrl = $state<string | null>(null);
  /// A copy is being made. From 0 to 1.
  progress = $state(0);
  making = $state(false);
  failure = $state<PreviewFailure | null>(null);
  /// The playhead is on a part of the light version that is not made yet.
  waiting = $state(false);
  /// For the timeline. Empty until `loadStrip`.
  strip = $state.raw<TimelineFrame[]>([]);
  /// For the timeline. Missing until `loadWaveform`; without peaks, no sound.
  waveform = $state.raw<TimelineSound | null>(null);

  /// Some arrive before the list they belong to.
  #stripUrls = new Map<number, string>();
  #player: PiecePlayer | null = null;
  #video: HTMLVideoElement | null = null;
  /// Where to start: asked for, or where the version that failed was.
  #resumeAt = 0;
  #closed = false;
  #stopListening: (() => void)[] = [];
  #ready: Promise<void>;

  constructor(path: string, version = "", startAt = 0) {
    this.path = path;
    this.#resumeAt = startAt;
    this.#version = version;
    this.#ready = this.#open();
    this.#ready.catch(() => {
      if (!this.#closed) this.failure = "unreadable";
    });
  }

  async #open() {
    // Before asking for anything: what is told meanwhile would be lost.
    const listeners = await Promise.all([
      listen<PreviewUpdate>("video-preview", ({ payload }) => {
        if (payload.id === this.id && !this.#closed) this.#apply(payload);
      }),
      listen<{ id: string; index: number; file: string }>("video-strip", ({ payload }) => {
        if (payload.id !== this.id) return;
        this.#stripUrls.set(payload.index, convertFileSrc(payload.file));
        this.strip = this.#withUrls(this.strip);
      }),
    ]);
    if (this.#closed) {
      for (const stop of listeners) stop();
      return;
    }
    this.#stopListening = listeners;

    const info = await invokeLogged<VideoPreviewInfo>("resolve_video_preview", {
      id: this.id,
      path: this.path,
      hevc: playsHevc(),
    });
    if (this.#closed) {
      this.#send("close_video_preview");
      return;
    }
    this.mode = info.mode;
    if (info.poster_path) this.posterUrl = convertFileSrc(info.poster_path);
    if (info.mode === "light") this.#makeAfter("light");
    else this.url = `${convertFileSrc(info.playback_path)}?v=${encodeURIComponent(this.#version)}`;
  }

  /// Follows the element that plays this. Use it as an attachment.
  connect = (video: HTMLVideoElement) => {
    this.#video = video;
    this.#player?.attach(video);
    const listeners = new AbortController();
    const { signal } = listeners;
    video.addEventListener("error", () => this.#onError(video), { signal });
    video.addEventListener(
      "loadedmetadata",
      () => {
        // The sound of a video it cannot decode does play, over nothing.
        if (video.videoWidth === 0) {
          this.#next(video);
          return;
        }
        if (this.#resumeAt > 0) video.currentTime = this.#resumeAt;
        this.#resumeAt = 0;
      },
      { signal },
    );
    return () => {
      listeners.abort();
      if (this.#video === video) this.#video = null;
    };
  };

  close() {
    if (this.#closed) return;
    this.#closed = true;
    for (const stop of this.#stopListening) stop();
    this.#player?.destroy();
    this.#send("close_video_preview");
  }

  /// Stops making the copy. What there is of a light version still plays.
  cancel = () => this.#send("cancel_video_preview");

  /// After a cancellation or a failure that may have passed.
  retry = () => this.#makeAfter(this.mode === "light" ? "light" : "native");

  /// Frames for the timeline, in `strip`. They arrive one by one.
  async loadStrip() {
    await this.#ready;
    if (this.#closed) return;
    const frames = await invokeLogged<{ at_ms: number; file: string | null }[]>(
      "request_filmstrip",
      { id: this.id },
    );
    this.strip = this.#withUrls(
      frames.map(({ at_ms, file }) => ({ atMs: at_ms, url: file && convertFileSrc(file) })),
    );
  }

  #withUrls(frames: TimelineFrame[]): TimelineFrame[] {
    return frames.map((frame, index) => ({
      ...frame,
      url: frame.url ?? this.#stripUrls.get(index) ?? null,
    }));
  }

  /// The sound over time, in `waveform`. Takes a while in a long video.
  async loadWaveform() {
    await this.#ready;
    if (this.#closed) return;
    const sound = await invokeLogged<{ peak_ms: number; peaks: number[] } | null>("get_waveform", {
      id: this.id,
    });
    if (sound) this.waveform = { peakMs: sound.peak_ms, peaks: sound.peaks };
  }

  #apply(update: PreviewUpdate) {
    switch (update.state) {
      case "poster":
        this.posterUrl = convertFileSrc(update.path);
        break;
      case "copying":
        this.mode = "proxy";
        this.progress = update.progress;
        break;
      case "copied":
        this.mode = "proxy";
        this.making = false;
        this.url = convertFileSrc(update.path);
        break;
      case "light":
        this.mode = "light";
        this.making = update.making;
        this.progress = madeShare(update.light);
        this.#play(update.light);
        break;
      case "failed":
        this.making = false;
        this.failure = update.reason;
        break;
    }
  }

  #play(light: LightStatus) {
    if (this.#player) {
      this.#player.update(light);
      return;
    }
    // Until then there is nothing to see, and the wait is explained.
    if (light.ready.length === 0) return;
    this.#player = new PiecePlayer(light, {
      urlOf: convertFileSrc,
      onWaiting: (seconds) => {
        this.waiting = seconds !== null;
        if (seconds !== null) this.#send("focus_video_preview", { seconds });
      },
      onError: (error) => {
        void reportError(String(error), { action: "light_preview", path: this.path });
        this.#giveUp();
      },
    });
    this.url = this.#player.url;
    if (this.#video) this.#player.attach(this.#video);
  }

  #onError(video: HTMLVideoElement) {
    const code = video.error?.code;
    // The other two are about the file, not about how it is encoded.
    if (code === MediaError.MEDIA_ERR_DECODE || code === MediaError.MEDIA_ERR_SRC_NOT_SUPPORTED) {
      this.#next(video);
    }
  }

  #next(video: HTMLVideoElement) {
    if (this.#closed || !this.url) return;
    if (this.mode === "light") {
      this.#giveUp();
      return;
    }
    this.#resumeAt = Math.max(this.#resumeAt, video.currentTime);
    this.#makeAfter(this.mode);
  }

  #makeAfter(failed: VideoPreviewMode) {
    this.failure = null;
    this.making = true;
    if (failed !== "light") {
      this.progress = 0;
      this.url = null;
    }
    this.#send("fall_back_video_preview", { failed, hevc: playsHevc() });
  }

  #giveUp() {
    this.cancel();
    this.#player?.destroy();
    this.#player = null;
    this.url = null;
    this.making = false;
    this.failure = "unreadable";
  }

  #send(command: string, args: Record<string, unknown> = {}) {
    invokeLogged(command, { id: this.id, ...args }).catch(() => {
      // Already in the log. Only one of them leaves the user waiting.
      if (command === "fall_back_video_preview" && !this.#closed) this.#giveUp();
    });
  }
}
