/// Demonstration data for the timeline. Only the development page uses it.
import { untrack } from "svelte";
import type { Attachment } from "svelte/attachments";

import type { TimelineFrame, TimelineSound } from "./backdrop";
import type { FramePlayer, TimelineEditor, TimelineOptions } from "./editor.svelte";
import { formatPrecise, frameAt } from "./time";

const TWO_HOURS = 7_200_000;

export function demoOptions(params: URLSearchParams): TimelineOptions {
  const fps = Number(params.get("fps")) || 25;
  const parts = Number(params.get("parts")) || 1;
  const durationMs = Number(params.get("duration")) || TWO_HOURS;
  const slot = durationMs / parts;
  return {
    durationMs,
    fps,
    // With several parts, a quarter of each slot is removed.
    segments: Array.from({ length: parts }, (_, i) => ({
      startMs: i * slot,
      endMs: parts === 1 ? durationMs : i * slot + slot * 0.75,
    })),
    keyframes: Array.from({ length: Math.ceil(durationMs / 10_000) }, (_, i) => i * 10_000),
  };
}

export function demoFrames(durationMs: number): TimelineFrame[] {
  const canvas = document.createElement("canvas");
  canvas.width = 170;
  canvas.height = 96;
  const context = canvas.getContext("2d");
  return Array.from({ length: 40 }, (_, i) => {
    if (context) {
      context.fillStyle = `hsl(${i * 9} 45% 40%)`;
      context.fillRect(0, 0, 170, 96);
      context.fillStyle = `hsl(${i * 9} 45% 65%)`;
      context.beginPath();
      context.arc(20 + i * 3, 48, 22, 0, 7);
      context.fill();
    }
    return { atMs: ((i + 0.5) * durationMs) / 40, url: canvas.toDataURL("image/jpeg") };
  });
}

export function demoSound(durationMs: number): TimelineSound {
  const count = 20_000;
  return {
    peakMs: durationMs / count,
    peaks: Array.from({ length: count }, (_, i) =>
      Math.round(Math.abs(Math.sin(i / 700) * Math.sin(i / 13)) * 200),
    ),
  };
}

/// Paints the time and number of each frame, so there is a "video" of any
/// length with nothing to download.
class CanvasPlayer implements FramePlayer {
  #canvas: HTMLCanvasElement;
  #editor: TimelineEditor;
  #frame = 0;

  constructor(canvas: HTMLCanvasElement, editor: TimelineEditor) {
    this.#canvas = canvas;
    this.#editor = editor;
  }

  show(ms: number) {
    const context = this.#canvas.getContext("2d");
    if (!context) return;
    const { width, height } = this.#canvas;
    const frame = frameAt(ms, this.#editor.fps);
    this.#canvas.dataset.frame = String(frame);
    context.fillStyle = `hsl(${(ms / this.#editor.durationMs) * 300} 25% 18%)`;
    context.fillRect(0, 0, width, height);
    context.fillStyle = "#f5f3ef";
    context.textAlign = "center";
    context.font = "600 56px 'Segoe UI', sans-serif";
    context.fillText(formatPrecise(ms), width / 2, height / 2);
    context.font = "24px 'Segoe UI', sans-serif";
    context.fillText(`#${frame}`, width / 2, height / 2 + 44);
  }

  play(rate: number) {
    this.pause();
    let position = this.#editor.playheadMs;
    let last = performance.now();
    const follow = (now: number) => {
      this.#frame = requestAnimationFrame(follow);
      position = Math.max(0, position + (now - last) * rate);
      last = now;
      this.show(Math.min(position, this.#editor.durationMs));
      this.#editor.playedTo(position);
    };
    this.#frame = requestAnimationFrame(follow);
  }

  pause() {
    cancelAnimationFrame(this.#frame);
  }
}

export function demoCanvas(editor: TimelineEditor): Attachment<HTMLCanvasElement> {
  return (canvas) =>
    untrack(() => {
      const player = new CanvasPlayer(canvas, editor);
      const disconnect = editor.connect(player);
      return () => {
        disconnect();
        player.pause();
      };
    });
}
