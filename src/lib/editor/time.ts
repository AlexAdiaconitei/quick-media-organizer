/// Times are whole milliseconds, as the cut engine expects. Frames are placed
/// on the closest millisecond, so 29.97 fps gives 0, 33, 67, 100…

const pad = (value: number, length = 2) => String(value).padStart(length, "0");

/// `h:mm:ss`, with `decimals` digits of a second when asked for.
export function formatClock(ms: number, decimals = 0): string {
  const whole = Math.max(0, Math.round(ms));
  const seconds = Math.floor(whole / 1000);
  const clock = `${Math.floor(seconds / 3600)}:${pad(Math.floor(seconds / 60) % 60)}:${pad(seconds % 60)}`;
  return decimals > 0 ? `${clock}.${pad(whole % 1000, 3).slice(0, decimals)}` : clock;
}

/// `m:ss`, with the hours only if there are any. In seconds, as players count.
export function formatShort(seconds: number): string {
  const clock = formatClock(Math.floor(seconds) * 1000);
  return clock.replace(/^0:0?/, "");
}

/// `h:mm:ss.mmm`, enough to tell any two frames apart.
export function formatPrecise(ms: number): string {
  return formatClock(ms, 3);
}

/// Reads `h:mm:ss.mmm`, `mm:ss` or plain seconds, with a point or a comma.
/// Null when it is not a time.
export function parseTime(text: string): number | null {
  const match = /^(?:(?:(\d+):)?(\d+):)?(\d+(?:[.,]\d*)?)$/.exec(text.trim());
  if (!match) return null;
  const hours = Number(match[1] ?? 0);
  const minutes = Number(match[2] ?? 0);
  const seconds = Number(match[3].replace(",", "."));
  // A larger unit turns the smaller one into a base-60 digit: 1:75 is a typo.
  if (match[2] !== undefined && seconds >= 60) return null;
  if (match[1] !== undefined && minutes >= 60) return null;
  return Math.round((hours * 3600 + minutes * 60 + seconds) * 1000);
}

export function frameTime(frame: number, fps: number): number {
  return Math.round((frame * 1000) / fps);
}

/// The frame on screen at a time. The half millisecond undoes the rounding of
/// `frameTime`, which may have put a frame slightly before its real start.
export function frameAt(ms: number, fps: number): number {
  return Math.max(0, Math.floor(((ms + 0.5) * fps) / 1000));
}

/// The start of the frame closest to a time.
export function toFrame(ms: number, fps: number): number {
  return frameTime(Math.max(0, Math.round((ms * fps) / 1000)), fps);
}

export function lastFrameTime(durationMs: number, fps: number): number {
  const count = Math.ceil((durationMs * fps) / 1000 - 1e-6);
  return frameTime(Math.max(0, count - 1), fps);
}
