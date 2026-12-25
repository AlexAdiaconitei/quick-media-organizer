/// Which piece of a light version the player needs next. No DOM in here.

/// As the backend reports it: see `src-tauri/src/preview/light.rs`.
export interface LightStatus {
  dir: string;
  mime: string;
  duration: number;
  piece_seconds: number;
  time_offset: number;
  pieces: number;
  /// Pieces that exist, as `[first, one past the last]`.
  ready: [number, number][];
  /// Pieces that start with a header of their own.
  headers: number[];
}

/// About half a minute, which is enough for the disk and little for memory.
const AHEAD = 8;
const KEEP_BEHIND = 5;
const KEEP_AHEAD = 12;
/// The first frame of a piece may start a hair after its nominal time.
const EDGE_SECONDS = 0.1;

export const isReady = (light: LightStatus, piece: number) =>
  light.ready.some(([start, end]) => piece >= start && piece < end);

/// The piece on screen at `seconds`.
export function pieceAt(light: LightStatus, seconds: number): number {
  const piece = Math.floor(Math.max(0, seconds) / light.piece_seconds);
  return Math.min(piece, Math.max(0, light.pieces - 1));
}

/// The next one to load, or null if what comes next is loaded or not made yet.
export function nextPiece(
  light: LightStatus,
  loaded: ReadonlySet<number>,
  seconds: number,
): number | null {
  const first = pieceAt(light, seconds - EDGE_SECONDS);
  const end = Math.min(first + AHEAD, light.pieces);
  for (let piece = first; piece < end; piece++) {
    if (loaded.has(piece)) continue;
    return isReady(light, piece) ? piece : null;
  }
  return null;
}

/// Loaded pieces that are too far from `seconds` to keep.
export function farPieces(
  light: LightStatus,
  loaded: ReadonlySet<number>,
  seconds: number,
): number[] {
  const current = pieceAt(light, seconds);
  return [...loaded].filter(
    (piece) => piece < current - KEEP_BEHIND || piece > current + KEEP_AHEAD,
  );
}

/// The header that goes before `piece`.
export function headerOf(light: LightStatus, piece: number): number | null {
  return light.headers.filter((header) => header <= piece).at(-1) ?? null;
}

const pad = (piece: number) => String(piece).padStart(5, "0");

export function pieceFile(light: LightStatus, piece: number): string {
  return `${light.dir}/${pad(piece)}.m4s`;
}

export function headerFile(light: LightStatus, header: number): string {
  return `${light.dir}/init_${pad(header)}.mp4`;
}

/// From 0 to 1.
export function madeShare(light: LightStatus): number {
  const made = light.ready.reduce((sum, [start, end]) => sum + end - start, 0);
  return light.pieces > 0 ? Math.min(1, made / light.pieces) : 0;
}
