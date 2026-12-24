import { error } from "@sveltejs/kit";

/// The timeline with demonstration data. A shipped build has no such page, and
/// the import is left out of it because the condition is then always false.
export async function load() {
  if (import.meta.env.DEV) {
    const { default: Demo } = await import("$lib/components/timeline/TimelineDemo.svelte");
    return { Demo };
  }
  error(404);
}
