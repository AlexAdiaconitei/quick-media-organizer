import { convertFileSrc } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { SvelteMap } from "svelte/reactivity";
import { invokeLogged } from "../errorReporter";
import type { MediaItem } from "../types";

export type Thumbnail = { url: string } | { error: "unreadable" | "noFfmpeg" };

interface ThumbnailResult {
  key: string;
  file: string | null;
  error: "unreadable" | "noFfmpeg" | null;
}

/// Lets a scroll settle, so passing by hundreds of files does not ask for them.
const SETTLE_MS = 60;

/// Another key once the file changes on disk.
function keyOf(item: MediaItem): string {
  return `${item.paths[0]}|${item.size_bytes}|${item.modified_at ?? ""}`;
}

/// Thumbnails of the files in sight, whichever view shows them. The backend
/// always gets the whole list and forgets what is no longer in it.
export class Thumbnails {
  #known = new SvelteMap<string, Thumbnail>();
  #wanted = new Map<string, { path: string; users: number }>();
  #timer: ReturnType<typeof setTimeout> | undefined;
  #listening: Promise<unknown> | undefined;
  #retried = new Set<string>();

  /// Undefined while it is being made.
  get(item: MediaItem): Thumbnail | undefined {
    return this.#known.get(keyOf(item));
  }

  /// Asks for the thumbnail of a file in sight. Call the result when it is not.
  want(item: MediaItem): () => void {
    const key = keyOf(item);
    const entry = this.#wanted.get(key) ?? { path: item.paths[0], users: 0 };
    entry.users += 1;
    this.#wanted.set(key, entry);
    if (!this.#known.has(key)) this.#schedule();

    return () => {
      entry.users -= 1;
      if (entry.users > 0) return;
      this.#wanted.delete(key);
      if (!this.#known.has(key)) this.#schedule();
    };
  }

  /// The image could not be loaded: the cache may have been emptied. Asked for
  /// once more and then given up.
  lost(item: MediaItem) {
    const key = keyOf(item);
    if (this.#retried.has(key)) {
      this.#known.set(key, { error: "unreadable" });
      return;
    }
    this.#retried.add(key);
    this.#known.delete(key);
    this.#schedule();
  }

  /// The cache was emptied, so losing an image says nothing about its file.
  askAgain() {
    this.#retried.clear();
  }

  #schedule() {
    clearTimeout(this.#timer);
    this.#timer = setTimeout(() => void this.#send(), SETTLE_MS);
  }

  async #send() {
    this.#listening ??= listen<ThumbnailResult>("thumbnail-ready", ({ payload }) => {
      this.#known.set(
        payload.key,
        payload.file ? { url: convertFileSrc(payload.file) } : { error: payload.error ?? "unreadable" },
      );
    });
    try {
      await this.#listening;
      const wanted = [...this.#wanted]
        .filter(([key]) => !this.#known.has(key))
        .map(([key, { path }]) => ({ key, path }));
      await invokeLogged("request_thumbnails", { wanted });
    } catch {
      // Already in the log. The files keep their placeholder.
    }
  }
}

export const thumbnails = new Thumbnails();
