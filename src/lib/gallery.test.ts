import { describe, expect, it } from "vitest";
import {
  capturedAt,
  dayLabel,
  filterGallery,
  gallerySections,
  modifiedAt,
  sortGallery,
  type GalleryFilter,
  type GallerySort,
} from "./gallery";
import type { MediaItem } from "./types";

const file = (file_name: string, extra: Partial<MediaItem> = {}): MediaItem => ({
  id: `/album/${file_name}`,
  paths: [`/album/${file_name}`],
  file_name,
  extension: file_name.split(".").pop() ?? "",
  size_bytes: 1,
  is_video: /mp4|mov/.test(file_name),
  kind: "single",
  ...extra,
});
const names = (items: MediaItem[]) => items.map((item) => item.file_name);

describe("sorting", () => {
  const sorted = (items: MediaItem[], sort: GallerySort, descending = false) =>
    names(sortGallery(items, sort, descending));

  it("reads the numbers in the names", () => {
    const items = ["IMG_10.jpg", "img_2.jpg", "IMG_1.jpg", "árbol.jpg", "zoo.jpg"].map((name) => file(name));
    const natural = ["árbol.jpg", "IMG_1.jpg", "img_2.jpg", "IMG_10.jpg", "zoo.jpg"];
    expect(sorted(items, "name")).toEqual(natural);
    expect(sorted(items, "name", true)).toEqual(natural.toReversed());
  });

  it("goes by size and by length, with what has none at the end", () => {
    const items = [
      file("a.mp4", { size_bytes: 30, duration_ms: 5000 }),
      file("b.jpg", { size_bytes: 10 }),
      file("c.mp4", { size_bytes: 20, duration_ms: 90_000 }),
    ];
    expect(sorted(items, "size")).toEqual(["b.jpg", "c.mp4", "a.mp4"]);
    expect(sorted(items, "size", true)).toEqual(["a.mp4", "c.mp4", "b.jpg"]);
    expect(sorted(items, "duration")).toEqual(["a.mp4", "c.mp4", "b.jpg"]);
    expect(sorted(items, "duration", true)).toEqual(["c.mp4", "a.mp4", "b.jpg"]);
  });

  it("goes by capture, or by modification when that is all there is", () => {
    const items = [
      file("a.jpg", { exif_date: "2024-03-01 10:00:00", modified_at: "2020-01-01 10:00:00" }),
      file("b.jpg", { modified_at: "2024-02-01 10:00:00" }),
      file("c.jpg"),
    ];
    expect(sorted(items, "captured")).toEqual(["b.jpg", "a.jpg", "c.jpg"]);
    expect(sorted(items, "captured", true)).toEqual(["a.jpg", "b.jpg", "c.jpg"]);
    expect(sorted(items, "modified")).toEqual(["a.jpg", "b.jpg", "c.jpg"]);
  });

  it("leaves the list it was given as it was", () => {
    const items = [file("b.jpg"), file("a.jpg")];
    sortGallery(items, "name", false);
    expect(names(items)).toEqual(["b.jpg", "a.jpg"]);
  });
});

describe("dates", () => {
  it("are in the time of the user", () => {
    // Whatever the time zone of the machine that runs this.
    const local = new Date(2024, 7, 12, 0, 30);
    const utc = local.toISOString().slice(0, 19).replace("T", " ");
    expect(modifiedAt(file("a.jpg", { modified_at: utc }))).toBe("2024-08-12 00:30:00");
    expect(capturedAt(file("a.jpg", { exif_date: "2024:08:12 00:30:00" }))).toBe("2024-08-12 00:30:00");
  });

  it("make a section of each day, and one of the files without any", () => {
    const at = (name: string, exif_date?: string) => file(name, { exif_date });
    const items = [at("a", "2024-08-12 09:00:00"), at("b", "2024-08-12 23:59:59"), at("c", "2024-08-13 00:00:00"), at("d")];
    expect(gallerySections(items, "captured")).toEqual([
      { day: "2024-08-12", count: 2 },
      { day: "2024-08-13", count: 1 },
      { day: "", count: 1 },
    ]);
    expect(gallerySections(items, "name")).toEqual([{ day: null, count: 4 }]);
    expect(gallerySections([], "name")).toEqual([]);
  });

  it("are written in full", () => {
    expect(dayLabel("en", "2024-08-12")).toMatch(/^Monday,? 12 August 2024$/);
    expect(dayLabel("es", "2024-08-12")).toBe("Lunes, 12 de agosto de 2024");
  });
});

describe("filters", () => {
  const items = [
    file("Playa 1.jpg"),
    file("playa 2.heic", { kind: "live_photo" }),
    file("Montaña.mp4"),
  ];
  const kept = (filter: Partial<GalleryFilter>) =>
    names(filterGallery(items, { kind: "all", status: "all", query: "", ...filter }, (item) => item === items[0]));

  it("tell kinds apart, and a Live Photo is a photo too", () => {
    expect(kept({ kind: "photos" })).toEqual(["Playa 1.jpg", "playa 2.heic"]);
    expect(kept({ kind: "videos" })).toEqual(["Montaña.mp4"]);
    expect(kept({ kind: "live" })).toEqual(["playa 2.heic"]);
  });

  it("tell what is done from what is not", () => {
    expect(kept({ status: "processed" })).toEqual(["Playa 1.jpg"]);
    expect(kept({ status: "pending" })).toEqual(["playa 2.heic", "Montaña.mp4"]);
  });

  it("search without minding capitals, accents or the order of the words", () => {
    expect(kept({ query: "MONTANA" })).toEqual(["Montaña.mp4"]);
    expect(kept({ query: "2 playa" })).toEqual(["playa 2.heic"]);
    expect(kept({ query: "playa", kind: "videos" })).toEqual([]);
  });
});
