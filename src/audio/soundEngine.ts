// ============================================================================
// Friendo Launcher — console sound engine + audio handoff.
// Every cue plays an original synthesized sample in `public/sounds/friendo/`.
// Each theme has bespoke surfaces and a matching menu score.
// ============================================================================

/** Navigation sound families chosen by the theme manifest (ADR-0005). */
export type SoundPack = "classic" | "bubble" | "velvet" | "chiptune" | "vita" | "orbit" | "lumen" | "covers" | "nuke" | "desk";

/** Every sound the launcher makes. */
export type Cue =
  | "tick"
  | "confirm"
  | "back"
  | "category"
  | "open"
  | "close"
  | "launch"
  | "trophy"
  | "trophyHardcore"
  | "notify"
  | "chat"
  | "chatSend"
  | "friend"
  | "error"
  | "boot"
  | "welcome"
  | "overlay"
  | "peel";

const BASE = "/sounds/friendo/";

type Navigation = "tick" | "confirm" | "back" | "category" | "open" | "close";
const SHARED_SAMPLES: Record<Exclude<Cue, Navigation>, string> = {
  launch: "launch_chime",
  trophy: "enter",
  trophyHardcore: "profile_tab",
  notify: "notif_banner",
  chat: "notif_chat",
  chatSend: "chat_send",
  friend: "nav_friend",
  error: "error_popup",
  boot: "boot_3",
  welcome: "omo_welcome",
  overlay: "overlay_pause",
  peel: "peel_fast",
};

type Surface = Record<Navigation, string> & Partial<Record<Exclude<Cue, Navigation>, string>>;
export const PACK_SAMPLES: Record<SoundPack, Surface> = {
  classic: { tick: "nav_cursor", confirm: "nav_select", back: "nav_back", category: "switch_shortcut_xmb", open: "window_chat", close: "nav_close" },
  orbit: { tick: "orbit_tick", confirm: "orbit_select", back: "orbit_back", category: "orbit_tab", open: "orbit_open", close: "close" },
  lumen: { tick: "lumen_tick", confirm: "lumen_select", back: "lumen_back", category: "lumen_tab", open: "lumen_open", close: "shop_close" },
  covers: { tick: "covers_tick", confirm: "covers_select", back: "covers_back", category: "covers_tab", open: "covers_open", close: "covers_close" },
  velvet: { tick: "velvet_tick", confirm: "confirm", back: "velvet_back", category: "velvet_tab", open: "velvet_open", close: "velvet_close" },
  bubble: { tick: "crystal_tick", confirm: "crystal_select", back: "crystal_back", category: "nav_page_swipe", open: "nav_open", close: "crystal_close" },
  vita: {
    tick: "nav_cursor2", confirm: "vita_select", back: "nav_cancel", category: "vita_page_navigate",
    open: "vita_open", close: "vita_menu_close", boot: "boot_vita", launch: "bubble_launch",
  },
  chiptune: { tick: "pixel_tick", confirm: "pixel_select", back: "pixel_back", category: "pixel_tab", open: "pixel_open", close: "pixel_close" },
  nuke: {
    tick: "nuke_tick", confirm: "nuke_select", back: "nuke_back", category: "nuke_tab",
    open: "nuke_open", close: "nuke_close", launch: "nuke_launch",
  },
  desk: { tick: "desk_tick", confirm: "desk_select", back: "desk_back", category: "desk_tab", open: "desk_open", close: "desk_close" },
};

/** Per-cue loudness (the raw samples are mastered differently). */
const CUE_GAIN: Partial<Record<Cue, number>> = { tick: 0.33, confirm: 0.68, back: 0.58, open: 0.64, close: 0.56, category: 0.56, launch: 0.74, boot: 0.65, notify: 0.72 };

/** Chirper id → its voice clips in the Friendo sound set. */
const CHIRPER_CLIPS: Record<string, string[]> = {
  friendo_crimson: ["angel_1", "angel_2", "angel_3", "angel_4"],
  friendo_sage: ["somarix_1", "somarix_2", "somarix_3"],
  usagishade: ["usagi_1", "usagi_2", "usagi_3", "usagi_4", "usagi_5"],
  usagiishii: ["ishii_1", "ishii_2", "ishii_3", "ishii_4", "ishii_5", "ishii_6", "ishii_7", "ishii_8", "ishii_9"],
  sora: ["sora_1"],
  tonic: ["tonic_1", "tonic_2", "tonic_3", "tonic_4"],
  makoto: ["makoto_1", "makoto_2", "makoto_3"],
  lyn: ["lyn_1", "lyn_2", "lyn_3"],
  marlix: ["marlix_1", "marlix_2", "marlix_3", "marlix_4"],
  redead: ["redead_1", "redead_2", "redead_3", "redead_4", "redead_5", "redead_6", "redead_7", "redead_8"],
  rubeme: ["rubeme_1", "rubeme_2", "rubeme_3", "rubeme_4", "rubeme_5", "rubeme_6"],
  furogii: ["furogii_1", "furogii_2", "furogii_3"],
};

/** Background music per pack (theme manifests may still give their own URL). */
export const PACK_BGM: Record<SoundPack, string> = {
  classic: BASE + "bgm/classic.mp3",
  velvet: BASE + "bgm/default.mp3",
  bubble: BASE + "bgm/bubble.mp3",
  vita: BASE + "bgm/usagi.mp3",
  covers: BASE + "bgm/covers.mp3",
  orbit: BASE + "bgm/orbit.mp3",
  lumen: BASE + "bgm/lumen.mp3",
  chiptune: BASE + "bgm/chiptune.mp3",
  nuke: BASE + "bgm/nuke.mp3",
  desk: BASE + "bgm/desk.mp3",
};

/** The sample file a cue plays in a pack. */
export function sampleFor(pack: SoundPack, cue: Cue): string {
  const samples = { ...SHARED_SAMPLES, ...(PACK_SAMPLES[pack] ?? PACK_SAMPLES.classic) };
  return BASE + samples[cue] + ".ogg";
}

/** A chirper's clip (one of its variants, picked by `pick` in [0,1)). */
export function chirperClip(chirperId: string, pick = Math.random()): string {
  const clips = CHIRPER_CLIPS[chirperId] ?? CHIRPER_CLIPS.friendo_crimson;
  return BASE + clips[Math.min(clips.length - 1, Math.floor(pick * clips.length))] + ".ogg";
}

type Bus = "navigation" | "alert" | "voice";
type PlayOptions = { minGapMs?: number; rate?: number; ignoreStandby?: boolean };
type ActiveSample = { source: AudioBufferSourceNode; gain: GainNode };

// Quiet at the existing slider settings, including on upgraded installations.
// Normalize down only: never amplify a quiet sample or a recording's noise.
export const EFFECT_LEVEL = 0.16;
export const AMBIENT_LEVEL = 0.24;
const levels = new WeakMap<AudioBuffer,number>();
export function sampleTrim(buffer: AudioBuffer): number {
  const saved = levels.get(buffer);
  if (saved !== undefined) return saved;
  let peak = 0;
  let loudest = 0;
  const windowSize = Math.max(1,Math.round(buffer.sampleRate * .05));
  for (let channel = 0; channel < buffer.numberOfChannels; ++channel) {
    const data = buffer.getChannelData(channel);
    for (let i=0; i<data.length; i+=windowSize) {
      let sum = 0;
      for (let j=i; j<Math.min(i+windowSize,data.length); ++j) {
        sum += data[j] * data[j];
        peak = Math.max(peak,Math.abs(data[j]));
      }
      loudest = Math.max(loudest,Math.sqrt(sum/windowSize));
    }
  }
  const scale = Math.min(1, .85 / (peak || .85), .18 / (loudest || .18));
  levels.set(buffer,scale);
  return scale;
}

export class SoundEngine {
  private ctx: AudioContext | null = null;
  private pack: SoundPack = "classic";
  private sfxVolume = 0.7;
  private output?: GainNode;
  private playing = new Map<Bus,ActiveSample>();
  private requests = new Map<Bus,number>();
  private lastNav = -Infinity;
  private tickStep = 0;
  private serial = 0;
  /**
   * Handoff fades, one per element. The music player and the menu BGM fade independently, so
   * resuming one must not cancel the other's fade-in (that left the music playing at volume 0).
   */
  private fades = new Map<HTMLMediaElement, number>();
  /** Per-element remembered playback position and target volume during standby handoff. */
  private handoff = new WeakMap<HTMLMediaElement, { pos: number; vol: number }>();
  private bgmVolume = 0.35;
  private bgmEnabled = false;
  private buffers = new Map<string, Promise<AudioBuffer | null>>();
  /** The last time each cue played: a held direction must not stack 30 ticks. */
  private lastPlayed = new Map<string, number>();

  // Custom audio elements (theme BGM / game soundbite / music handoff)
  private customBgmAudio: HTMLAudioElement | null = null;
  private nextMenu: { url: string; audio: HTMLAudioElement } | null = null;
  private menuTimer?: number;
  private menuProgress = 0;
  private theme: { url: string; audio: HTMLAudioElement } | null = null;
  private pendingTheme: HTMLAudioElement | null = null;
  private outgoing: HTMLAudioElement | null = null;
  private mixTimer?: number;
  private holdTimer?: number;
  private themeLevel = 0;
  private tailLevel = 0;
  private menuLevel = 1;
  private soundbiteAudio: HTMLAudioElement | null = null;
  private rememberedPositionSec: number | null = null;
  private rememberedTrackUrl: string | null = null;
  private deferredMenuUrl: string | null = null;
  private isStandbyMuted = false;

  private ensureContext(): AudioContext | null {
    if (typeof window === "undefined") return null;
    if (this.ctx) {
      if (this.ctx.state === "suspended") {
        void this.ctx.resume().catch(() => {});
      }
      return this.ctx;
    }
    const AudioCtx = window.AudioContext || (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (!AudioCtx) return null;
    try {
      this.ctx = new AudioCtx();
      this.output = this.ctx.createGain();
      this.output.gain.value = this.sfxVolume * EFFECT_LEVEL;
      this.output.connect(this.ctx.destination);
      return this.ctx;
    } catch {
      return null;
    }
  }

  private ambientGain(): number {
    return this.bgmVolume * AMBIENT_LEVEL * (this.soundbiteAudio ? .25 : this.menuLevel);
  }

  private previewGain(): number {
    return this.sfxVolume * .8 * EFFECT_LEVEL;
  }

  /** Stops the handoff fade on `el` only (never touches other audio elements). */
  private clearFade(el: HTMLMediaElement | null | undefined): void {
    if (!el) return;
    const timer = this.fades.get(el);
    if (timer !== undefined) {
      window.clearInterval(timer);
      this.fades.delete(el);
    }
  }

  /** Cancels any active handoff fade for `el` (and clears stored handoff state unless `keepHandoff` is set). */
  public cancelFade(el: HTMLMediaElement | null | undefined, keepHandoff = false): void {
    if (!el) return;
    this.clearFade(el);
    if (!keepHandoff) this.handoff.delete(el);
  }

  /** Runs `tick` every `everyMs` on `el` until it returns true, then calls `done`. */
  private startFade(
    el: HTMLMediaElement,
    everyMs: number,
    tick: (step: number) => boolean,
    done: () => void = () => {},
  ): void {
    this.clearFade(el);
    let step = 0;
    const timer = window.setInterval(() => {
      step += 1;
      if (!tick(step)) return;
      this.clearFade(el);
      done();
    }, everyMs);
    this.fades.set(el, timer);
  }

  public setVolumes(sfx: number, bgm: number): void {
    const oldBgm = this.bgmVolume;
    this.sfxVolume = Math.max(0, Math.min(1, sfx));
    this.bgmVolume = Math.max(0, Math.min(1, bgm));
    if (this.output) this.output.gain.value = this.sfxVolume * EFFECT_LEVEL;
    if (this.sfxVolume <= .01) {
      for (const source of this.playing.values()) source.source.stop();
      this.playing.clear();
      this.requests.clear();
      if (this.soundbiteAudio) this.stopSoundbite(true);
    }
    if (this.bgmVolume <= .01) this.clearThemes();
    else if (oldBgm !== this.bgmVolume) this.applyThemeMix();
    if (this.soundbiteAudio) this.soundbiteAudio.volume = this.previewGain();
    if (this.customBgmAudio && !this.isStandbyMuted && oldBgm !== this.bgmVolume) {
      this.clearFade(this.customBgmAudio);
      this.applyMenuMix();
    }
    if (this.bgmVolume <= 0.01) {
      this.stopAmbientBgm();
    }
  }

  public getRememberedPositionSec(): number | null {
    return this.rememberedPositionSec;
  }

  public setSoundPack(pack: SoundPack, warm = true): void {
    if (this.pack === pack) return;
    this.pack = pack;
    if (!warm || this.sfxVolume <= 0.01) return;
    // Warm the navigation samples so the first tick is not late.
    (["tick", "confirm", "back", "category"] as Cue[]).forEach((c) => void this.load(sampleFor(pack, c)));
  }

  public getSoundPack(): SoundPack {
    return this.pack;
  }

  private load(url: string): Promise<AudioBuffer | null> {
    const cached = this.buffers.get(url);
    if (cached) {
      this.buffers.delete(url);
      this.buffers.set(url, cached);
      return cached;
    }
    const ctx = this.ensureContext();
    if (!ctx || typeof fetch === "undefined") return Promise.resolve(null);
    const p = fetch(url)
      .then((r) => (r.ok ? r.arrayBuffer() : Promise.reject(new Error(String(r.status)))))
      .then((buf) => ctx.decodeAudioData(buf))
      .catch(() => {
        this.buffers.delete(url);
        return null;
      });
    while (this.buffers.size >= 16) {
      const oldest = this.buffers.keys().next().value;
      if (!oldest) break;
      this.buffers.delete(oldest);
    }
    this.buffers.set(url, p);
    return p;
  }

  /** Plays one sample at the effects volume. `minGapMs` drops repeats closer than that. */
  private playUrl(url: string, gain: number, opts: PlayOptions, bus: Bus): void {
    if (this.sfxVolume <= 0.01 || (this.isStandbyMuted && !opts.ignoreStandby)) return;
    const now = typeof performance !== "undefined" ? performance.now() : Date.now();
    const last = this.lastPlayed.get(url) ?? -Infinity;
    if (opts.minGapMs && now - last < opts.minGapMs) return;
    if (bus === "navigation") this.lastNav = now;
    this.lastPlayed.set(url, now);
    const token = ++this.serial;
    this.requests.set(bus, token);
    this.ensureContext();
    void this.load(url).then((buffer) => {
      const ctx = this.ctx;
      if (this.requests.get(bus) !== token || !this.output) return;
      if (!buffer || !ctx || this.sfxVolume <= 0.01 || (this.isStandbyMuted && !opts.ignoreStandby)) return;
      const src = ctx.createBufferSource();
      src.buffer = buffer;
      if (opts.rate) src.playbackRate.value = opts.rate;
      const g = ctx.createGain();
      g.gain.value = gain * sampleTrim(buffer);
      src.connect(g);
      g.connect(this.output);
      const previous = this.playing.get(bus);
      if (previous) {
        previous.gain.gain.setTargetAtTime(0,ctx.currentTime,.004);
        previous.source.stop(ctx.currentTime+.02);
      }
      this.playing.set(bus,{source:src,gain:g});
      src.onended = () => {
        if (this.playing.get(bus)?.source === src) this.playing.delete(bus);
        src.disconnect();
        g.disconnect();
      };
      src.start();
    });
  }

  /** Plays a cue from the current pack. */
  public play(cue: Cue, opts: PlayOptions = {}): void {
    const navigation = ["tick", "confirm", "category", "back", "open", "close"].includes(cue);
    // An action can already have played a slider, section or launch sample.
    // Drop the generic confirm from the shell for the same user input.
    if (cue === "confirm" && performance.now() - this.lastNav < 45) return;
    this.playUrl(sampleFor(this.pack, cue), CUE_GAIN[cue] ?? .72, {
      ...opts,
      ignoreStandby: opts.ignoreStandby || cue === "launch",
    }, navigation || cue === "launch" || cue === "overlay" ? "navigation" : "alert");
  }

  /** Navigation tick; deeper levels play slightly lower. */
  public playTick(depth = 0): void {
    const d = Math.max(-3, Math.min(6, depth));
    // Subtle movement only during a run. A first step always has the original attack.
    const now = performance.now();
    if (now - this.lastNav < 70) return;
    this.tickStep = now - this.lastNav > 340 ? 0 : (this.tickStep + 1) % 4;
    const contour = [1, 1.037, .982, 1.019];
    this.play("tick", { minGapMs: 70, rate: contour[this.tickStep] * (1 - d * .015) });
  }

  public playConfirm(): void {
    this.play("confirm", { minGapMs: 60 });
  }

  public playBack(): void {
    this.play("back", { minGapMs: 60 });
  }

  public playCategory(): void {
    this.play("category", { minGapMs: 80 });
  }

  public playOpen(): void {
    this.play("open", { minGapMs: 80 });
  }

  public playClose(): void {
    this.play("close", { minGapMs: 80 });
  }

  public playLaunch(): void {
    this.play("launch");
  }

  public playTrophy(hardcore = false): void {
    this.play(hardcore ? "trophyHardcore" : "trophy", { ignoreStandby: true, minGapMs: 450 });
  }

  public playPeel(): void {
    this.play("peel");
  }

  public playNotify(kind: "banner" | "chat" = "banner"): void {
    this.play(kind === "chat" ? "chat" : "notify", { minGapMs: 400, ignoreStandby: true });
  }

  public playChatSend(): void {
    this.play("chatSend");
  }

  /** Plays one of a Chirper's voice clips. */
  public playChirper(chirperId: string): void {
    this.playUrl(chirperClip(chirperId), .65, { minGapMs: 300, ignoreStandby: true }, "voice");
  }

  public playWelcomeCue(): void {
    this.play("boot", { ignoreStandby: true });
  }

  public playError(): void {
    this.play("error", { minGapMs: 300 });
  }

  /** HUD (in-game guide) opening. */
  public playOverlay(): void {
    this.play("overlay", { ignoreStandby: true });
  }

  /** Menu music: the theme's own file, else the pack's ambient track. */
  public startAmbientBgm(customUrl?: string | null): void {
    if (this.bgmVolume <= 0.01 || this.isStandbyMuted || typeof Audio === "undefined") return;
    this.deferredMenuUrl = null;
    const url = customUrl || PACK_BGM[this.pack];
    if (this.nextMenu?.url === url) return;
    this.cancelMenuChange();
    if (this.customBgmAudio && this.rememberedTrackUrl === url) {
      void this.customBgmAudio.play().catch(() => {});
      return;
    }
    try {
      const audio = new Audio(url);
      audio.loop = true;
      this.bgmEnabled = true;
      if (!this.customBgmAudio) {
        audio.volume = this.ambientGain();
        this.customBgmAudio = audio;
        this.rememberedTrackUrl = url;
        void audio.play().catch(() => {});
        return;
      }
      // Keep the outgoing arrangement audible until the new decoder is ready.
      audio.volume = 0;
      this.nextMenu = { audio, url };
      const fail = () => {
        if (this.nextMenu?.audio === audio) this.cancelMenuChange();
      };
      audio.addEventListener("error", fail, { once: true });
      void audio.play().then(() => {
        if (this.nextMenu?.audio !== audio) return;
        // A return from standby can still be fading up. Take over at the
        // actual output level so two timers never write to the same element.
        const level = this.ambientGain();
        const initial = level > 0 ? Math.min(1, (this.customBgmAudio?.volume ?? level) / level) : 1;
        this.clearFade(this.customBgmAudio);
        const start = performance.now();
        this.menuTimer = window.setInterval(() => {
          const t = Math.min(1, (performance.now() - start) / 680);
          this.menuProgress = .5 - .5 * Math.cos(Math.PI * t);
          this.applyMenuMix(initial + (1 - initial) * Math.min(1, t * 2));
          if (t >= 1) {
            const old = this.customBgmAudio;
            this.customBgmAudio = audio;
            this.rememberedTrackUrl = url;
            this.nextMenu = null;
            this.cancelMenuChange();
            this.dispose(old);
          }
        }, 16);
      }).catch(fail);
    } catch {
      this.cancelMenuChange();
    }
  }

  private applyMenuMix(ramp = 1): void {
    const level = this.ambientGain() * ramp;
    if (this.customBgmAudio) this.customBgmAudio.volume = level * (1 - this.menuProgress);
    if (this.nextMenu) this.nextMenu.audio.volume = level * this.menuProgress;
  }

  private cancelMenuChange(): void {
    window.clearInterval(this.menuTimer);
    this.menuTimer = undefined;
    this.menuProgress = 0;
    const pending = this.nextMenu;
    this.nextMenu = null;
    this.dispose(pending?.audio ?? null);
    if (pending) this.applyMenuMix();
  }

  public stopAmbientBgm(): void {
    this.clearFade(this.customBgmAudio);
    this.bgmEnabled = false;
    this.deferredMenuUrl = null;
    this.dispose(this.customBgmAudio);
    this.customBgmAudio = null;
    this.cancelMenuChange();
  }

  private dispose(audio: HTMLAudioElement | null): void {
    if (!audio) return;
    audio.pause();
    audio.removeAttribute("src");
    audio.load();
  }

  public cancelPendingTheme(): void {
    const pending = this.pendingTheme;
    this.pendingTheme = null;
    this.dispose(pending);
  }

  // Keep the old music through the focus debounce, but don't keep a different
  // game's song playing for a whole download or an extended scroll.
  public waitForNextTheme(): void {
    if (!this.theme || this.holdTimer !== undefined) return;
    this.holdTimer = window.setTimeout(() => {
      this.holdTimer = undefined;
      this.fadeToMenu();
    }, 1550);
  }

  private applyThemeMix(): void {
    const level = this.bgmVolume * AMBIENT_LEVEL;
    if (this.theme) this.theme.audio.volume = this.themeLevel * level;
    if (this.outgoing) this.outgoing.volume = this.tailLevel * level;
    if (!this.isStandbyMuted) this.applyMenuMix();
  }

  private clearThemes(): void {
    window.clearInterval(this.mixTimer);
    window.clearTimeout(this.holdTimer);
    this.mixTimer = this.holdTimer = undefined;
    this.cancelPendingTheme();
    const previous = this.theme;
    this.theme = null;
    this.dispose(previous?.audio ?? null);
    this.dispose(this.outgoing);
    this.outgoing = null;
    this.themeLevel = this.tailLevel = 0;
    this.menuLevel = 1;
  }

  private fadeToMenu(): void {
    if (this.theme) this.blend(null);
  }

  private blend(next: typeof this.theme): void {
    window.clearTimeout(this.holdTimer);
    this.holdTimer = undefined;
    window.clearInterval(this.mixTimer);
    this.clearFade(this.customBgmAudio);
    // If interrupted, preserve the louder voice and its actual level.
    if (this.themeLevel >= this.tailLevel) {
      this.dispose(this.outgoing);
      this.outgoing = this.theme?.audio ?? null;
      this.tailLevel = this.themeLevel;
    } else {
      this.dispose(this.theme?.audio ?? null);
    }
    this.theme = next;
    const fromMenu = this.menuLevel;
    const fromTail = this.tailLevel;
    const start = performance.now();
    const duration = next ? 1050 : 720;
    const tick = () => {
      const t = Math.min(1, (performance.now() - start) / duration);
      // Complementary raised-cosine ramps keep the sum under the music ceiling.
      const mix = .5 - .5 * Math.cos(Math.PI * t);
      this.themeLevel = next ? mix : 0;
      this.tailLevel = fromTail * (1 - mix);
      this.menuLevel = fromMenu * (1 - mix) + (next ? 0 : mix);
      this.applyThemeMix();
      if (t >= 1) {
        window.clearInterval(this.mixTimer);
        this.mixTimer = undefined;
        this.dispose(this.outgoing);
        this.outgoing = null;
      }
    };
    this.mixTimer = window.setInterval(tick, 16);
    tick();
  }

  private playTheme(url: string): void {
    this.cancelPendingTheme();
    if (this.theme?.url === url) {
      window.clearTimeout(this.holdTimer);
      this.holdTimer = undefined;
      return;
    }
    const audio = new Audio(url);
    audio.volume = 0;
    this.pendingTheme = audio;
    const finish = () => {
      if (this.pendingTheme === audio) this.cancelPendingTheme();
      if (this.theme?.audio === audio) this.fadeToMenu();
    };
    audio.addEventListener("ended", finish);
    audio.addEventListener("error", finish);
    audio.addEventListener("timeupdate", () => {
      if (this.theme?.audio === audio && audio.duration - audio.currentTime <= .9) this.fadeToMenu();
    });
    void audio.play().then(() => {
      if (this.pendingTheme !== audio) return;
      this.pendingTheme = null;
      this.blend({ audio, url });
    }).catch(finish);
  }

  public playSoundbite(url: string | null | undefined, music = false): void {
    if (!url || (music ? this.bgmVolume : this.sfxVolume) <= .01 || this.isStandbyMuted || typeof Audio === "undefined") {
      this.stopSoundbite();
      return;
    }
    try {
      if (music && !this.soundbiteAudio) return this.playTheme(url);
      this.stopSoundbite(true);
      if (music) return this.playTheme(url);
      const audio = new Audio(url);
      audio.volume = this.previewGain();
      this.soundbiteAudio = audio;
      this.applyMenuMix();
      const finish = () => { if (this.soundbiteAudio === audio) this.stopSoundbite(); };
      audio.addEventListener("ended", finish);
      audio.addEventListener("error", finish);
      void audio.play().catch(finish);
    } catch {
      this.stopSoundbite();
    }
  }

  public stopSoundbite(immediate = false): void {
    this.cancelPendingTheme();
    if (immediate) this.clearThemes();
    else this.fadeToMenu();
    const clip = this.soundbiteAudio;
    this.soundbiteAudio = null;
    this.dispose(clip);
    if ((clip || immediate) && !this.isStandbyMuted && this.customBgmAudio) {
      this.applyMenuMix();
    }
  }

  /**
   * Audio Handoff — Called when launching a game.
   * Smoothly fades out BGM / active music element and remembers exact playback second!
   */
  public fadeOutAndRememberPosition(externalAudioEl?: HTMLAudioElement | null): number {
    this.deferredMenuUrl = externalAudioEl ? null : (this.nextMenu?.url ?? this.deferredMenuUrl);
    if (!externalAudioEl) this.cancelMenuChange();
    this.isStandbyMuted = true;
    this.stopSoundbite(true);

    let savedSec = 0;
    const targetAudio = externalAudioEl ?? this.customBgmAudio;
    if (targetAudio) {
      savedSec = targetAudio.currentTime || 0;
      if (!externalAudioEl || this.rememberedPositionSec === null) {
        this.rememberedPositionSec = savedSec;
      }
      const prev = this.handoff.get(targetAudio);
      // Ramp down from the actual current volume (never spike louder mid-fade-in),
      // while preserving the original target volume for restore/next resume.
      const fadeFromVol = targetAudio.volume;
      const restoreVol = this.fades.has(targetAudio) && prev ? prev.vol : fadeFromVol;
      this.handoff.set(targetAudio, { pos: savedSec, vol: restoreVol });
      this.clearFade(targetAudio);
      this.startFade(
        targetAudio,
        35,
        (step) => {
          targetAudio.volume = Math.max(0, fadeFromVol * (1 - step / 8));
          return step >= 8;
        },
        () => {
          targetAudio.pause();
          targetAudio.volume = restoreVol;
        },
      );
    }

    return savedSec;
  }

  /**
   * Audio Handoff — Called when returning from a game.
   * Restores exact remembered second and fades back in cleanly!
   */
  public resumeExactPosition(externalAudioEl?: HTMLAudioElement | null, overrideSec?: number | null): void {
    this.isStandbyMuted = false;
    const pendingUrl = externalAudioEl ? null : this.deferredMenuUrl;
    if (!externalAudioEl) this.deferredMenuUrl = null;
    const targetAudio = externalAudioEl ?? this.customBgmAudio;
    const saved = targetAudio ? this.handoff.get(targetAudio) : undefined;
    const resumeSec = overrideSec ?? saved?.pos ?? this.rememberedPositionSec;

    if (targetAudio && resumeSec !== null && resumeSec >= 0) {
      try {
        const wasFading = this.fades.has(targetAudio);
        // Only this element's fade: the music player and the menu BGM resume independently.
        this.clearFade(targetAudio);
        targetAudio.currentTime = resumeSec;
        const targetVol = externalAudioEl
          ? (wasFading && saved ? saved.vol : targetAudio.volume)
          : this.ambientGain();
        this.handoff.set(targetAudio, { pos: resumeSec, vol: targetVol });
        targetAudio.volume = 0;
        void targetAudio.play().catch(() => {});
        this.startFade(
          targetAudio,
          40,
          (step) => {
            targetAudio.volume = Math.min(targetVol, targetVol * (step / 10));
            return step >= 10;
          },
          () => {
            this.handoff.delete(targetAudio);
          },
        );
      } catch {
        // ignore seek errors
      }
      if (pendingUrl && this.bgmEnabled && this.bgmVolume > 0.01) {
        this.startAmbientBgm(pendingUrl);
      }
    } else if (!externalAudioEl && this.bgmVolume > 0.01 && this.bgmEnabled) {
      this.startAmbientBgm(pendingUrl ?? this.rememberedTrackUrl);
    }
  }
}

export const soundEngine = new SoundEngine();
