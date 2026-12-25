import { tick } from "svelte";

import { t } from "../i18n";
import type { Notices } from "./notices.svelte";
import type { Preferences } from "./preferences.svelte";
import type { Workspace } from "./workspace.svelte";

/// Who wants a folder, when it is not to arm it.
interface Choosing {
  title: string;
  onChoose: (folder: string) => void;
  onClose: () => void;
}

/// The "save to folder" dialog.
export class FolderPickerState {
  open = $state(false);
  query = $state("");
  selection = $state<string | null>(null);
  choosing = $state.raw<Choosing | null>(null);
  #initialQuery = "";
  #workspace: Workspace;
  #preferences: Preferences;
  #notices: Notices;

  constructor(workspace: Workspace, preferences: Preferences, notices: Notices) {
    this.#workspace = workspace;
    this.#preferences = preferences;
    this.#notices = notices;
  }

  show = () => {
    this.choosing = null;
    this.#open(this.#workspace.data.armed_folder);
  };

  /// Asks for a folder and gives it to `onChoose`.
  choose(choosing: Choosing) {
    this.choosing = choosing;
    this.#open(null);
  }

  #open(armed: string | null | undefined) {
    this.query = armed ?? "";
    this.selection = armed ?? null;
    this.#initialQuery = this.query;
    this.open = true;
  }

  confirm = async () => {
    const folder = (this.query || this.selection || "").trim();
    if (!folder) {
      this.#notices.show(t(this.#preferences.locale, "chooseFolder"), true, 5000);
      return;
    }
    const { choosing } = this;
    if (choosing) {
      this.#close();
      choosing.onChoose(folder);
      return;
    }
    if (await this.#workspace.armFolder(folder)) {
      this.open = false;
      this.#workspace.focusRename();
    }
  };

  close = () => {
    const typed = this.query.trim();
    if (typed && typed !== this.#initialQuery.trim()) {
      // `window.confirm` would block the webview and ignore the app's
      // language; the answer comes back through the confirm notice instead.
      this.#notices.confirm = {
        message: t(this.#preferences.locale, "folderPicker.discard"),
        onConfirm: () => {
          this.#notices.confirm = null;
          this.#close();
        },
      };
      return;
    }
    this.#close();
  };

  #close() {
    this.open = false;
    void tick().then(this.choosing?.onClose);
  }
}
