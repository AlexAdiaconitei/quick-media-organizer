import { getErrorLog, getErrorLogPath } from "../errorReporter";
import { translate, type Locale } from "../i18n";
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

/// Everything the app tells the user in passing: the toast, the pending yes/no
/// question, the note under the trim panel and the highlighted shortcut.
export class Notices {
  message = $state("");
  isError = $state(false);
  /// Pending yes/no question, rendered by `ConfirmDialog`.
  confirm = $state<ConfirmPrompt | null>(null);
  trim = $state("");
  /// The shortcut that was just used, so the bar can light it up.
  activeKey = $state<ShortcutAction | null>(null);
  errorLogCount = $state(0);
  errorLogPath = $state("logs/app-errors.jsonl");

  #hiding: ReturnType<typeof setTimeout> | undefined;

  show(message: string, error = false, duration = 2200) {
    this.message = message;
    this.isError = error;
    // The one of a message shown before would cut this one short.
    clearTimeout(this.#hiding);
    if (duration <= 0) return;
    this.#hiding = setTimeout(this.dismiss, duration);
  }

  fail(error: unknown, duration = 8000) {
    this.show(String(error), true, duration);
  }

  showStorage(locale: Locale, { key, args }: StorageNotice) {
    this.show(translate(locale, key, args), true, 12000);
  }

  dismiss = () => {
    this.message = "";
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
