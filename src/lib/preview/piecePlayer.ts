import {
  farPieces,
  headerFile,
  headerOf,
  isReady,
  nextPiece,
  pieceAt,
  pieceFile,
  type LightStatus,
} from "./pieces";

/// Rounding must not leave the first frame a microsecond before zero, where
/// the browser would drop it with every frame that depends on it.
const NUDGE_SECONDS = 0.0005;

interface Options {
  urlOf: (file: string) => string;
  /// The playhead is where nothing has been made yet, or no longer is.
  onWaiting: (seconds: number | null) => void;
  onError: (error: unknown) => void;
}

/// Feeds a `<video>` with the pieces around its playhead, also while the rest
/// are still being made. Assign `url` to its `src`.
export class PiecePlayer {
  readonly url: string;
  #media = new MediaSource();
  #buffer: SourceBuffer | null = null;
  #light: LightStatus;
  #options: Options;
  #video: HTMLVideoElement | null = null;
  #loaded = new Set<number>();
  /// Fetched once: there are few and they are tiny.
  #headers = new Map<number, ArrayBuffer>();
  #lastHeader: number | null = null;
  #busy = false;
  #again = false;
  #waiting = false;
  #listeners = new AbortController();

  constructor(light: LightStatus, options: Options) {
    this.#light = light;
    this.#options = options;
    this.url = URL.createObjectURL(this.#media);
    this.#media.addEventListener(
      "sourceopen",
      () => {
        // It also fires when something is added after the end was reached.
        if (this.#buffer) return;
        try {
          this.#buffer = this.#media.addSourceBuffer(light.mime);
          this.#buffer.timestampOffset = NUDGE_SECONDS - light.time_offset;
          this.#media.duration = light.duration;
        } catch (error) {
          this.#options.onError(error);
          return;
        }
        void this.#load();
      },
      { signal: this.#listeners.signal },
    );
  }

  /// Call it once the element exists.
  attach(video: HTMLVideoElement) {
    this.#video = video;
    const { signal } = this.#listeners;
    for (const event of ["seeking", "timeupdate", "waiting"]) {
      video.addEventListener(event, () => void this.#load(), { signal });
    }
    void this.#load();
  }

  update(light: LightStatus) {
    this.#light = light;
    void this.#load();
  }

  destroy() {
    this.#listeners.abort();
    URL.revokeObjectURL(this.url);
  }

  get #destroyed() {
    return this.#listeners.signal.aborted;
  }

  /// One at a time: a buffer refuses anything while it takes a piece.
  async #load() {
    if (this.#busy) {
      this.#again = true;
      return;
    }
    this.#busy = true;
    try {
      do {
        this.#again = false;
        while (!this.#destroyed && (await this.#loadNext()));
      } while (this.#again && !this.#destroyed);
    } catch (error) {
      if (!this.#destroyed) this.#options.onError(error);
    } finally {
      this.#busy = false;
    }
  }

  /// False when there is nothing to load for now.
  async #loadNext(): Promise<boolean> {
    const buffer = this.#buffer;
    const light = this.#light;
    if (!buffer || !this.#video || this.#media.readyState === "closed") return false;

    const time = this.#video.currentTime;
    this.#tellIfWaiting(time);
    const piece = nextPiece(light, this.#loaded, time);
    if (piece === null) {
      this.#finish();
      return false;
    }

    const header = headerOf(light, piece);
    if (header === null) return false;
    const bytes = await this.#fetch(pieceFile(light, piece));
    if (header !== this.#lastHeader) {
      const start = this.#headers.get(header) ?? (await this.#fetch(headerFile(light, header)));
      this.#headers.set(header, start);
      await this.#change(() => buffer.appendBuffer(start));
      this.#lastHeader = header;
    }
    await this.#change(() => buffer.appendBuffer(bytes));
    this.#loaded.add(piece);

    for (const far of farPieces(light, this.#loaded, this.#video.currentTime)) {
      const start = far * light.piece_seconds;
      await this.#change(() => buffer.remove(start, start + light.piece_seconds));
      this.#loaded.delete(far);
    }
    return true;
  }

  /// So that the video ends instead of waiting for more.
  #finish() {
    const last = this.#light.pieces - 1;
    if (this.#media.readyState === "open" && this.#loaded.has(last)) this.#media.endOfStream();
  }

  #tellIfWaiting(time: number) {
    const waiting = !isReady(this.#light, pieceAt(this.#light, time));
    if (!waiting && !this.#waiting) return;
    this.#waiting = waiting;
    this.#options.onWaiting(waiting ? time : null);
  }

  async #fetch(file: string): Promise<ArrayBuffer> {
    const { signal } = this.#listeners;
    const response = await fetch(this.#options.urlOf(file), { signal });
    if (!response.ok) throw new Error(`${response.status} reading ${file}`);
    return response.arrayBuffer();
  }

  #change(start: () => void): Promise<void> {
    const buffer = this.#buffer;
    if (!buffer || this.#destroyed) return Promise.reject(new Error("The player is gone."));
    return new Promise((resolve, reject) => {
      const finished = new AbortController();
      const { signal } = finished;
      const done = (settle: () => void) => () => {
        finished.abort();
        settle();
      };
      buffer.addEventListener("updateend", done(resolve), { signal });
      buffer.addEventListener("error", done(() => reject(new Error("A piece was refused."))), {
        signal,
      });
      try {
        start();
      } catch (error) {
        finished.abort();
        reject(error);
      }
    });
  }
}
