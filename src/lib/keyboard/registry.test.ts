import { describe, expect, it, vi } from "vitest";

import { createKeyHandler, type Shortcut, type ShortcutContext } from "./registry";

function press(key: string) {
  return { key, preventDefault: vi.fn() } as unknown as KeyboardEvent;
}

function shortcut(id: string, key: string, extra: Partial<Shortcut> = {}): Shortcut {
  return { id, matches: (event) => event.key === key, run: vi.fn(), ...extra };
}

function context(
  id: string,
  shortcuts: Shortcut[],
  extra: Partial<ShortcutContext> = {},
): ShortcutContext {
  return { id, active: () => true, shortcuts, ...extra };
}

describe("createKeyHandler", () => {
  it("runs only the first match, so what is on top wins", () => {
    const top = shortcut("top", "Escape");
    const below = shortcut("below", "Escape");
    const event = press("Escape");

    expect(createKeyHandler([context("a", [top]), context("b", [below])])(event)).toBe("top");
    expect(top.run).toHaveBeenCalledOnce();
    expect(below.run).not.toHaveBeenCalled();
    expect(event.preventDefault).toHaveBeenCalledOnce();
  });

  it("skips contexts that are not active", () => {
    const handle = createKeyHandler([
      context("closed", [shortcut("closed", "x")], { active: () => false, exclusive: true }),
      context("open", [shortcut("open", "x")]),
    ]);
    expect(handle(press("x"))).toBe("open");
  });

  it("stops at an exclusive context and leaves the key to the browser", () => {
    const below = shortcut("below", "x");
    const event = press("x");
    const handle = createKeyHandler([
      context("dialog", [], { exclusive: true }),
      context("page", [below]),
    ]);

    expect(handle(event)).toBeNull();
    expect(below.run).not.toHaveBeenCalled();
    expect(event.preventDefault).not.toHaveBeenCalled();
  });

  it("passes the key on when the shortcut does not apply right now", () => {
    const handle = createKeyHandler([
      context("a", [shortcut("off", "x", { when: () => false }), shortcut("on", "x")]),
    ]);
    expect(handle(press("x"))).toBe("on");
  });
});
