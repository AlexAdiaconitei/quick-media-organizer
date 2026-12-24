import { t } from "../i18n";
import { modLabel } from "../shortcuts";
import type { Notices } from "./notices.svelte";
import type { Preferences } from "./preferences.svelte";
import type { Workspace } from "./workspace.svelte";

/// The "save to folder" dialog.
export class FolderPickerState {
  open = $state(false);
  query = $state("");
  selection = $state<string | null>(null);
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
    const armed = this.#workspace.data.armed_folder;
    this.query = armed ?? "";
    this.selection = armed ?? null;
    this.#initialQuery = this.query;
    this.open = true;
    this.#notices.flashKey(modLabel("F"));
  };

  confirm = async () => {
    const folder = (this.query || this.selection || "").trim();
    if (!folder) {
      this.#notices.show(t(this.#preferences.locale, "chooseFolder"), true, 5000);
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
          this.open = false;
        },
      };
      return;
    }
    this.open = false;
  };
}
