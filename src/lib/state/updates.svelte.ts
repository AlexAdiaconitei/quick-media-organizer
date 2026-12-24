import { format } from "../i18n";
import {
  checkForUpdate,
  installUpdate,
  loadUpdateContext,
  type AvailableUpdate,
} from "../updater";
import type { Notices } from "./notices.svelte";
import type { Preferences } from "./preferences.svelte";

/// The app's own updates, and the links that come with them.
export class Updates {
  available = $state<AvailableUpdate | null>(null);
  releasesUrl = $state<string | null>(null);
  repositoryUrl = $state<string | null>(null);
  dialogOpen = $state(false);
  installing = $state(false);
  progress = $state(0);
  #notices: Notices;
  #preferences: Preferences;

  constructor(notices: Notices, preferences: Preferences) {
    this.#notices = notices;
    this.#preferences = preferences;
  }

  async scheduleCheck() {
    const context = await loadUpdateContext();
    this.releasesUrl = context?.releases_url ?? null;
    this.repositoryUrl = context?.repository_url ?? null;
    if (!context?.updater_configured) return;

    setTimeout(() => {
      void checkForUpdate().then((update) => {
        this.available = update;
      });
    }, 4000);
  }

  async install() {
    this.installing = true;
    this.progress = 0;
    try {
      await installUpdate((fraction) => (this.progress = fraction));
    } catch (error) {
      this.installing = false;
      this.#notices.show(
        format(this.#preferences.locale, "update.failed", { error: String(error) }),
        true,
        10000,
      );
    }
  }
}
