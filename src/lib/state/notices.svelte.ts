import { getErrorLog, getErrorLogPath } from "../errorReporter";
import { format, translate, type Locale } from "../i18n";
import type { ShortcutAction } from "../keyboard/reference";
import type { StorageNotice } from "../types";

export interface ConfirmPrompt {
  message: string;
  /// "OK" if missing.
  confirmLabel?: string;
  /// It cannot be undone, or it is about many files: Enter alone does not
  /// accept it.
  careful?: boolean;
  onConfirm: () => void;
  onCancel?: () => void;
}

/// `info` says what was done and `warning` what is missing to do it: both go
/// away on their own. An `error` stays until the user closes it.
export type NoticeKind = "info" | "warning" | "error";

export interface Notice {
  id: number;
  kind: NoticeKind;
  /// A message key or the text itself.
  text: string;
  /// It came from somewhere else, and may not be written for the user.
  foreign?: boolean;
}

/// What a notice says on screen. Something that is not a message of the app
/// goes with what can be done about it.
export function noticeText(locale: Locale, { text, foreign }: Notice): string {
  const known = translate(locale, text);
  return foreign && known === text ? format(locale, "notices.unexpected", { detail: text }) : known;
}

/// Everything the app tells the user in passing: the notices, the pending
/// yes/no question, the note under the trim panel and the highlighted shortcut.
export class Notices {
  /// The last thing said, until it goes away. One replaces the other.
  passing = $state.raw<Notice | null>(null);
  /// Oldest first.
  errors = $state.raw<Notice[]>([]);
  /// Pending yes/no question, rendered by `ConfirmDialog`.
  confirm = $state<ConfirmPrompt | null>(null);
  trim = $state("");
  /// The shortcut that was just used, so the bar can light it up.
  activeKey = $state<ShortcutAction | null>(null);
  errorLogCount = $state(0);
  errorLogPath = $state("logs/app-errors.jsonl");

  #count = 0;
  #hiding: ReturnType<typeof setTimeout> | undefined;

  /// The newest text on screen, or nothing.
  readonly message = $derived.by(() => {
    const all = [...this.errors, ...(this.passing ? [this.passing] : [])];
    return all.reduce((last, notice) => (notice.id > last.id ? notice : last), { id: 0, text: "" }).text;
  });

  show(text: string, duration = 2200) {
    this.#pass("info", text, duration);
  }

  /// Something is missing to do what the user wanted, and this says what.
  warn(text: string, duration = 6000) {
    this.#pass("warning", text, duration);
  }

  #pass(kind: NoticeKind, text: string, duration: number) {
    const notice = { id: ++this.#count, kind, text };
    this.passing = notice;
    // The one of a message shown before would cut this one short.
    clearTimeout(this.#hiding);
    this.#hiding = setTimeout(() => this.dismiss(notice.id), duration);
  }

  /// Something went wrong. `error` is a message key, or whatever was caught.
  fail(error: unknown) {
    this.#keep({ text: String(error), foreign: true });
  }

  /// Same, with a text that is already for the user.
  problem(text: string): number {
    return this.#keep({ text });
  }

  #keep(what: Pick<Notice, "text" | "foreign">): number {
    const others = this.errors.filter(({ text }) => text !== what.text);
    this.errors = [...others, { id: ++this.#count, kind: "error", ...what }];
    return this.#count;
  }

  showStorage(locale: Locale, { key, args }: StorageNotice) {
    this.problem(translate(locale, key, args));
  }

  dismiss = (id: number) => {
    if (this.passing?.id === id) this.passing = null;
    this.errors = this.errors.filter((notice) => notice.id !== id);
  };

  cancelConfirm = () => {
    const prompt = this.confirm;
    this.confirm = null;
    prompt?.onCancel?.();
  };

  showTrim(message: string) {
    this.trim = message;
    setTimeout(() => {
      if (this.trim === message) this.trim = "";
    }, 12000);
  }

  flashKey(key: ShortcutAction) {
    this.activeKey = key;
    setTimeout(() => {
      if (this.activeKey === key) this.activeKey = null;
    }, 200);
  }

  async refreshErrorLog() {
    this.errorLogCount = (await getErrorLog()).length;
    this.errorLogPath = await getErrorLogPath();
  }
}
