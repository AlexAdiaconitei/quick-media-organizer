import type { Locale, MediaItem } from "./types";

export type GalleryKind = "all" | "photos" | "videos" | "live";
export type GalleryStatus = "all" | "pending" | "processed";
export type GallerySort = "captured" | "name" | "modified" | "size" | "duration";

export interface GalleryFilter {
  kind: GalleryKind;
  status: GalleryStatus;
  query: string;
}

/// The files of one day, or all of them when the order is not by date.
export interface GallerySection {
  /// `2024-08-12`, empty for files without a date, null for no day at all.
  day: string | null;
  count: number;
}

/// `IMG_2` before `IMG_10`, and capitals and accents where they would be
/// looked for.
const names = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });
/// `IMG_2` before `IMG_10`.
export const naturalCompare = names.compare;

const pad = (value: number) => String(value).padStart(2, "0");

/// The backend sends this one in UTC, unlike the date of a capture.
export function modifiedAt(item: MediaItem): string {
  const date = new Date(`${(item.modified_at ?? "").replace(" ", "T").replace(/Z?$/, "Z")}`);
  if (Number.isNaN(date.getTime())) return "";
  const day = [date.getFullYear(), pad(date.getMonth() + 1), pad(date.getDate())].join("-");
  return `${day} ${[date.getHours(), date.getMinutes(), date.getSeconds()].map(pad).join(":")}`;
}

/// When it was taken, as far as it is known. Same rule as the queue.
export function capturedAt(item: MediaItem): string {
  const known = item.exif_date?.replace(/^(\d{4}):(\d{2}):(\d{2})/, "$1-$2-$3").replace("T", " ");
  return known || modifiedAt(item);
}

const plain = (text: string) =>
  text
    .normalize("NFD")
    .replace(/\p{Diacritic}/gu, "")
    .toLowerCase();

/// Live Photos are photos too. Every word of the search has to be in the name.
export function filterGallery(
  items: readonly MediaItem[],
  { kind, status, query }: GalleryFilter,
  isProcessed: (item: MediaItem) => boolean,
): MediaItem[] {
  const words = plain(query).split(/\s+/).filter(Boolean);
  return items.filter((item) => {
    if (kind === "photos" && item.is_video) return false;
    if (kind === "videos" && !item.is_video) return false;
    if (kind === "live" && item.kind !== "live_photo") return false;
    if (status !== "all" && isProcessed(item) !== (status === "processed")) return false;
    if (words.length === 0) return true;
    const name = plain(item.file_name);
    return words.every((word) => name.includes(word));
  });
}

/// A new list. What is not known, such as the length of a photo, goes last in
/// both directions.
export function sortGallery(
  items: readonly MediaItem[],
  sort: GallerySort,
  descending: boolean,
): MediaItem[] {
  const value: Record<GallerySort, (item: MediaItem) => string | number | null> = {
    captured: capturedAt,
    modified: modifiedAt,
    name: () => null,
    size: (item) => item.size_bytes,
    duration: (item) => item.duration_ms ?? null,
  };
  const direction = descending ? -1 : 1;
  const known = items.map((item) => ({ item, value: value[sort](item) || null }));
  known.sort((a, b) => {
    if (a.value === null || b.value === null) {
      if (a.value !== b.value) return a.value === null ? 1 : -1;
    } else if (a.value !== b.value) {
      return a.value < b.value ? -direction : direction;
    }
    const byName =
      names.compare(a.item.file_name, b.item.file_name) || (a.item.id < b.item.id ? -1 : 1);
    return byName * (sort === "name" ? direction : 1);
  });
  return known.map(({ item }) => item);
}

/// Of a list that is already sorted.
export function gallerySections(
  items: readonly MediaItem[],
  sort: GallerySort,
): GallerySection[] {
  if (items.length === 0) return [];
  if (sort !== "captured" && sort !== "modified") return [{ day: null, count: items.length }];
  const dateOf = sort === "captured" ? capturedAt : modifiedAt;
  const sections: GallerySection[] = [];
  for (const item of items) {
    const day = dateOf(item).slice(0, 10);
    const last = sections.at(-1);
    if (last?.day === day) last.count += 1;
    else sections.push({ day, count: 1 });
  }
  return sections;
}

export function dayLabel(locale: Locale, day: string): string {
  const [year, month, date] = day.split("-").map(Number);
  const label = new Intl.DateTimeFormat(locale === "es" ? "es-ES" : "en-GB", {
    weekday: "long",
    day: "numeric",
    month: "long",
    year: "numeric",
  }).format(new Date(year, month - 1, date));
  return label.charAt(0).toUpperCase() + label.slice(1);
}
