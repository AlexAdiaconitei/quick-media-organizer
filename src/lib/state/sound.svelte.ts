/// Whether the videos of one screen are heard, and how loud. It starts as the
/// option says, and what is chosen while watching lasts until the app is closed
/// or the option changes. It never changes the option.
export class Sound {
  volume = $state(1);
  #chosen = $state.raw<{ on: boolean; byDefault: boolean } | null>(null);
  #byDefault: () => boolean;

  constructor(byDefault: () => boolean) {
    this.#byDefault = byDefault;
  }

  get on(): boolean {
    const byDefault = this.#byDefault();
    return this.#chosen?.byDefault === byDefault ? this.#chosen.on : byDefault;
  }

  set on(on: boolean) {
    this.#chosen = { on, byDefault: this.#byDefault() };
  }

  toggle = () => {
    this.on = !this.on;
    // Turned on at zero, nothing would be heard.
    if (this.on && this.volume === 0) this.volume = 1;
  };

  setVolume = (volume: number) => {
    this.volume = Math.min(1, Math.max(0, volume));
    this.on = this.volume > 0;
  };

  /// Use it as an attachment of the `<video>`.
  connect = (video: HTMLVideoElement) => {
    video.muted = !this.on;
    video.volume = this.volume;
  };
}
