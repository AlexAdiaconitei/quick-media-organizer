import { invokeLogged } from "../errorReporter";
import { detectLocale, isLocale, type Locale } from "../i18n";
import type { AppSettings, LayoutMode } from "../types";
import type { Notices } from "./notices.svelte";

/// Settings that belong to the user rather than to the open folder.
export class Preferences {
  locale = $state<Locale>("en");
  showWelcome = $state(true);
  dontShowAgain = $state(false);
  showMetadata = $state(true);
  videoWithSound = $state(false);
  layoutMode = $state<LayoutMode>("sidebar");
  previewCacheGb = $state(5);
  #saving = $state(false);
  #notices: Notices;

  constructor(notices: Notices) {
    this.#notices = notices;
  }

  async load(): Promise<AppSettings> {
    const settings = await invokeLogged<AppSettings>("get_app_settings");
    // A stored choice wins: detection is only for a first run. Reading it as
    // "es or detect" meant picking English on a Spanish machine never stuck.
    this.locale = isLocale(settings.locale) ? settings.locale : detectLocale();
    this.showWelcome = !settings.first_run_completed;
    this.showMetadata = settings.show_metadata ?? true;
    this.videoWithSound = settings.video_with_sound ?? false;
    this.layoutMode = settings.layout_mode ?? "sidebar";
    this.previewCacheGb = settings.preview_cache_gb ?? 5;
    return settings;
  }

  /// Saves on every change once `startSaving` was called, so the defaults
  /// shown while starting up never overwrite what is stored. Call it while a
  /// component initialises.
  autosave() {
    $effect(() => {
      void this.showMetadata;
      void this.layoutMode;
      void this.videoWithSound;
      if (this.#saving) void this.save();
    });
  }

  startSaving() {
    this.#saving = true;
  }

  async save() {
    try {
      await invokeLogged<AppSettings>("set_ui_preferences", {
        layoutMode: this.layoutMode,
        showMetadata: this.showMetadata,
        videoWithSound: this.videoWithSound,
      });
    } catch (error) {
      this.#notices.fail(error);
    }
  }

  changeLocale = async (next: Locale) => {
    this.locale = next;
    await invokeLogged("set_locale", { locale: next });
  };

  changePreviewCache = async (gigabytes: number) => {
    const previous = this.previewCacheGb;
    this.previewCacheGb = gigabytes;
    try {
      await invokeLogged("set_preview_cache_limit", { gigabytes });
    } catch (error) {
      this.previewCacheGb = previous;
      this.#notices.fail(error);
    }
  };

  async finishWelcome() {
    this.showWelcome = false;
    if (!this.dontShowAgain) return;
    try {
      await invokeLogged("complete_first_run");
    } catch (error) {
      this.#notices.fail(error);
    }
  }
}
