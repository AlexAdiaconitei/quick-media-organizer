import { beforeEach, afterEach, describe, expect, it, vi } from "vitest";

const backend = vi.hoisted(() => ({
  requests: [] as string[][],
  deliver: (_: unknown) => {},
}));

vi.mock("@tauri-apps/api/core", () => ({ convertFileSrc: (path: string) => `asset:${path}` }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: async (_: string, handler: (event: unknown) => void) => {
    backend.deliver = (payload) => handler({ payload });
  },
}));
vi.mock("../errorReporter", () => ({
  invokeLogged: async (_: string, { wanted }: { wanted: { path: string }[] }) => {
    backend.requests.push(wanted.map(({ path }) => path));
  },
}));

import type { MediaItem } from "../types";
import { Thumbnails } from "./thumbnails.svelte";

const item = (name: string, size = 1): MediaItem => ({
  id: name,
  paths: [name],
  file_name: name,
  extension: "jpg",
  modified_at: "2024-01-01 10:00:00",
  size_bytes: size,
  is_video: false,
  kind: "single",
});
const settle = () => vi.advanceTimersByTimeAsync(100);
const answer = (name: string, result: { file?: string; error?: string }) =>
  backend.deliver({ key: `${name}|1|2024-01-01 10:00:00`, file: null, error: null, ...result });

let thumbnails: Thumbnails;
beforeEach(() => {
  vi.useFakeTimers();
  backend.requests.length = 0;
  thumbnails = new Thumbnails();
});
afterEach(() => vi.useRealTimers());

describe("thumbnails", () => {
  it("asks once for everything in sight", async () => {
    thumbnails.want(item("a"));
    thumbnails.want(item("b"));
    await settle();
    expect(backend.requests).toEqual([["a", "b"]]);
  });

  it("never asks for what only passed by", async () => {
    const release = thumbnails.want(item("a"));
    release();
    thumbnails.want(item("b"));
    await settle();
    expect(backend.requests).toEqual([["b"]]);
  });

  it("tells the backend when something goes out of sight", async () => {
    const release = thumbnails.want(item("a"));
    await settle();
    release();
    await settle();
    expect(backend.requests).toEqual([["a"], []]);
  });

  it("makes an image again every time that the cache is emptied", async () => {
    thumbnails.want(item("a"));
    await settle();
    for (const file of ["1.jpg", "2.jpg"]) {
      answer("a", { file });
      thumbnails.askAgain();
      thumbnails.lost(item("a"));
      await settle();
    }
    expect(backend.requests).toEqual([["a"], ["a"], ["a"]]);
  });

  it("keeps a file wanted while another view shows it", async () => {
    const release = thumbnails.want(item("a"));
    thumbnails.want(item("a"));
    release();
    await settle();
    expect(backend.requests).toEqual([["a"]]);
  });

  it("does not ask again for what arrived or failed", async () => {
    thumbnails.want(item("a"));
    thumbnails.want(item("bad"));
    await settle();
    answer("a", { file: "a.jpg" });
    answer("bad", { error: "unreadable" });
    expect(thumbnails.get(item("a"))).toEqual({ url: "asset:a.jpg" });
    expect(thumbnails.get(item("bad"))).toEqual({ error: "unreadable" });

    thumbnails.want(item("a"));
    thumbnails.want(item("bad"));
    await settle();
    expect(backend.requests).toEqual([["a", "bad"]]);
  });

  it("asks again when the file changes", async () => {
    thumbnails.want(item("a"));
    await settle();
    answer("a", { file: "a.jpg" });
    expect(thumbnails.get(item("a", 2))).toBeUndefined();
    thumbnails.want(item("a", 2));
    await settle();
    expect(backend.requests).toEqual([["a"], ["a"]]);
  });

  it("makes a lost image again only once", async () => {
    thumbnails.want(item("a"));
    await settle();
    answer("a", { file: "a.jpg" });
    thumbnails.lost(item("a"));
    await settle();
    expect(backend.requests).toEqual([["a"], ["a"]]);
    answer("a", { file: "a.jpg" });
    thumbnails.lost(item("a"));
    await settle();
    expect(backend.requests).toHaveLength(2);
    expect(thumbnails.get(item("a"))).toEqual({ error: "unreadable" });
  });
});
