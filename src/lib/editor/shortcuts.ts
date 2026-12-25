import type { Shortcut, ShortcutContext } from "../keyboard/registry";
import { hasModifier, modKey } from "../shortcuts";
import type { App } from "../state/app.svelte";
import type { TimelineEditor } from "./editor.svelte";

const tagOf = (event: KeyboardEvent) => (event.target as HTMLElement | null)?.tagName ?? "";

const plain = (name: string) => (event: KeyboardEvent) =>
  !hasModifier(event) && !event.altKey && event.key.toLowerCase() === name;
const arrow = (name: string, shift: boolean) => (event: KeyboardEvent) =>
  !hasModifier(event) && !event.altKey && event.key === name && event.shiftKey === shift;

/// The keys of the timeline, ready to go before the ones of the view that
/// contains it.
export function timelineShortcuts(editor: TimelineEditor): ShortcutContext[] {
  return [
    {
      id: "timeline.field",
      active: (event) => ["INPUT", "TEXTAREA", "SELECT"].includes(tagOf(event)),
      exclusive: true,
      shortcuts: [],
    },
    {
      id: "timeline",
      active: () => true,
      shortcuts: timelineKeys(editor),
    },
  ];
}

function timelineKeys(editor: TimelineEditor): Shortcut[] {
  return [
    {
      id: "timeline.play",
      matches: (event) => plain(" ")(event) && tagOf(event) !== "BUTTON",
      run: () => editor.togglePlay(),
    },
    { id: "timeline.reverse", matches: plain("j"), run: () => editor.shuttle(-1) },
    { id: "timeline.pause", matches: plain("k"), run: () => editor.pause() },
    { id: "timeline.forward", matches: plain("l"), run: () => editor.shuttle(1) },
    { id: "timeline.previousFrame", matches: arrow("ArrowLeft", false), run: () => editor.stepFrames(-1) },
    { id: "timeline.nextFrame", matches: arrow("ArrowRight", false), run: () => editor.stepFrames(1) },
    { id: "timeline.previousSecond", matches: arrow("ArrowLeft", true), run: () => editor.stepSeconds(-1) },
    { id: "timeline.nextSecond", matches: arrow("ArrowRight", true), run: () => editor.stepSeconds(1) },
    { id: "timeline.start", matches: plain("home"), run: () => editor.seek(0) },
    { id: "timeline.end", matches: plain("end"), run: () => editor.seek(editor.durationMs) },
    { id: "timeline.markIn", matches: plain("i"), run: () => editor.markIn() },
    { id: "timeline.markOut", matches: plain("o"), run: () => editor.markOut() },
    { id: "timeline.split", matches: plain("s"), run: () => editor.split() },
    {
      // Mac keyboards have no other delete key.
      id: "timeline.remove",
      matches: (event) => plain("delete")(event) || plain("backspace")(event),
      run: () => editor.remove(),
    },
    {
      id: "timeline.redo",
      matches: (event) => (event.shiftKey && modKey(event) === "z") || modKey(event) === "y",
      run: () => editor.redo(),
    },
    { id: "timeline.undo", matches: (event) => modKey(event) === "z", run: () => editor.undo() },
    {
      id: "timeline.cancelDrag",
      matches: plain("escape"),
      when: () => editor.dragging !== null,
      run: () => editor.cancelDrag(),
    },
    {
      id: "timeline.clearMarks",
      matches: plain("escape"),
      when: () => editor.hasMarks,
      run: () => editor.clearMarks(),
    },
  ];
}

/// The keys of the whole editor. Escape leaves one thing at a time, and the
/// editor last: by then the cuts are saved.
export function editorShortcuts(app: App): Shortcut[] {
  const { editing } = app;
  const timeline = editing?.timeline;
  return [
    ...(timeline ? timelineKeys(timeline) : []),
    { id: "editor.result", matches: plain("p"), run: () => editing?.toggleResult() },
    { id: "editor.export", matches: (event) => modKey(event) === "e", run: () => editing?.export.show() },
    {
      id: "editor.stopResult",
      matches: plain("escape"),
      when: () => !!timeline?.showingResult,
      run: () => timeline?.pause(),
    },
    {
      id: "editor.leave",
      matches: (event) => plain("escape")(event) && !event.repeat,
      run: () => void app.leaveEditor(),
    },
    { id: "editor.help", matches: (event) => event.key === "?", run: app.openHelp },
  ];
}
