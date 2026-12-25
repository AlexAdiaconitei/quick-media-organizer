import { invokeLogged } from "../errorReporter";
import { detectLocale, isLocale, type Locale } from "../i18n";
import { rememberLanguage } from "../splash";
import type { AppSettings, LayoutMode } from "../types";
import type { Notices } from "./notices.svelte";

/// Settings that belong to the user rather than to the open folder.
export class Preferences {
  locale = $state<Locale>("en");
  /// The rules, on screen instead of Home. See `introduce`.
  showWelcome = $state(false);
  showMetadata = $state(true);
  videoWithSound = $state(false);
  /// The bar of shortcuts is unfolded.
  showShortcuts = $state(true);
  layoutMode = $state<LayoutMode>("sidebar");
  previewCacheGb = $state(5);
  #saving = $state(false);
  #notices: Notices;

  constructor(notices: Notices) {
    this.#notices = notices;
  }

  /// What was stored, before anything is drawn.
  apply(settings: AppSettings) {
    // A stored choice wins: detection is only for a first run. Reading it as
    // "es or detect" meant picking English on a Spanish machine never stuck.
    this.locale = isLocale(settings.locale) ? settings.locale : detectLocale();
    rememberLanguage(this.locale);
    this.showMetadata = settings.show_metadata ?? true;
    this.videoWithSound = settings.video_with_sound ?? false;
    this.showShortcuts = settings.show_shortcuts ?? true;
    this.layoutMode = settings.layout_mode ?? "sidebar";
    this.previewCacheGb = settings.preview_cache_gb ?? 5;
  }

  /// Saves on every change once `startSaving` was called, so the defaults
  /// shown while starting up never overwrite what is stored. Call it while a
  /// component initialises.
  autosave() {
    $effect(() => {
      void this.showMetadata;
      void this.layoutMode;
      void this.videoWithSound;
      void this.showShortcuts;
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
        showShortcuts: this.showShortcuts,
      });
    } catch (error) {
      this.#notices.fail(error);
    }
  }

  changeLocale = async (next: Locale) => {
    this.locale = next;
    rememberLanguage(next);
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

  /// Shows the rules, once in the life of the app. They count as seen from
  /// here, so that closing the window is as good a way out as any other.
  async introduce() {
    this.showWelcome = true;
    try {
      await invokeLogged("complete_first_run");
    } catch (error) {
      this.#notices.fail(error);
    }
  }
}
