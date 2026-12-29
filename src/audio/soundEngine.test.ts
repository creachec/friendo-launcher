import { existsSync } from "node:fs";
import { join } from "node:path";
import { afterEach, describe, expect, it, vi } from "vitest";
import { AMBIENT_LEVEL, EFFECT_LEVEL, SoundEngine, sampleTrim, chirperClip, PACK_BGM, PACK_SAMPLES, sampleFor, type Cue, type SoundPack } from "./soundEngine";

const PUBLIC = join(__dirname, "..", "..", "public");
const CUES: Cue[] = [
  "tick", "confirm", "back", "category", "open", "close", "launch", "trophy", "trophyHardcore",
  "notify", "chat", "chatSend", "friend", "error", "boot", "welcome", "overlay", "peel",
];
const PACKS = Object.keys(PACK_SAMPLES) as SoundPack[];

describe("sound engine (original bundled samples)", () => {
  it("has a sample file on disk for every cue of every pack", () => {
    for (const pack of PACKS) {
      for (const cue of CUES) {
        const url = sampleFor(pack, cue);
        expect(url.startsWith("/sounds/friendo/"), url).toBe(true);
        expect(existsSync(join(PUBLIC, url)), `${pack}/${cue} → ${url}`).toBe(true);
      }
      expect(existsSync(join(PUBLIC, PACK_BGM[pack])), PACK_BGM[pack]).toBe(true);
    }
  });

  it("packs change the sound: Vita uses the Vita set, Palco the soft confirm", () => {
    expect(sampleFor("orbit", "category")).toBe("/sounds/friendo/orbit_tab.ogg");
    expect(sampleFor("vita", "open")).toBe("/sounds/friendo/vita_open.ogg");
    expect(sampleFor("vita", "category")).toBe("/sounds/friendo/vita_page_navigate.ogg");
    expect(sampleFor("velvet", "confirm")).toBe("/sounds/friendo/confirm.ogg");
    expect(sampleFor("classic", "confirm")).toBe("/sounds/friendo/nav_select.ogg");
  });

  it("gives each chirper its own voice clips", () => {
    expect(chirperClip("redead", 0)).toBe("/sounds/friendo/redead_1.ogg");
    expect(chirperClip("redead", 0.999)).toBe("/sounds/friendo/redead_8.ogg");
    expect(existsSync(join(PUBLIC, chirperClip("usagiishii", 0.5)))).toBe(true);
    // Unknown id falls back to the house chirper instead of silence.
    expect(chirperClip("nope", 0)).toBe("/sounds/friendo/angel_1.ogg");
  });
});

describe("quiet mix across all windows", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.useRealTimers();
  });

  function sample(value: number) {
    return {
      numberOfChannels: 1, sampleRate: 1000,
      getChannelData: () => new Float32Array(100).fill(value),
    } as unknown as AudioBuffer;
  }

  function mixer() {
    const gains: number[] = [];
    const stops: number[] = [];
    const starts: number[] = [];
    class AudioMock {
      state = "running";
      currentTime = 0;
      createGain() {
        const index = gains.length;
        gains.push(0);
        return { gain: { set value(n: number) { gains[index] = n; }, setTargetAtTime: vi.fn() }, connect:vi.fn(), disconnect:vi.fn() };
      }
      createBufferSource() {
        return { playbackRate:{value:1}, connect:vi.fn(), disconnect:vi.fn(),
          start: () => starts.push(gains.length), stop:(n=0) => stops.push(n) };
      }
      async decodeAudioData() { return sample(.1); }
    }
    vi.stubGlobal("AudioContext", AudioMock);
    vi.stubGlobal("fetch", vi.fn(async () => ({ ok:true, arrayBuffer:async () => new ArrayBuffer(1) })));
    return {engine:new SoundEngine(), gains, starts, stops};
  }

  it("caps loud samples without boosting a quiet cue", () => {
    expect(sampleTrim(sample(.12))).toBe(1);
    expect(sampleTrim(sample(.9))).toBeCloseTo(.2);
    const peak = sample(0);
    peak.getChannelData = () => new Float32Array([1.1]);
    expect(sampleTrim(peak)).toBeCloseTo(.85 / 1.1);
  });

  it.each(PACKS)("applies the quieter master and mutes playing effects in %s", async (pack) => {
    const {engine,gains,starts,stops} = mixer();
    engine.setSoundPack(pack,false);
    engine.setVolumes(1,0);
    // Both calls represent one input event, regardless of OS scheduling.
    const clock = vi.spyOn(performance,"now").mockReturnValue(1000);
    try {
      engine.playCategory();
      clock.mockReturnValue(1044);
      engine.playConfirm();
    } finally {
      clock.mockRestore();
    }
    await vi.waitFor(() => expect(starts).toHaveLength(1));
    expect(gains[0]).toBeCloseTo(.16);
    expect(gains[0]*gains[1]).toBeLessThan(.1);
    engine.setVolumes(0,0);
    expect(stops).toHaveLength(1);
    expect(gains[0]).toBe(0);
    engine.playChirper("redead");
    engine.playTrophy();
    engine.playOverlay();
    expect(fetch).toHaveBeenCalledTimes(1);
  });

  it("accepts a separate confirmation after the 45 ms suppression window", async () => {
    const {engine,starts} = mixer();
    const clock = vi.spyOn(performance,"now").mockReturnValue(1000);
    try {
      engine.playCategory();
      clock.mockReturnValue(1045);
      engine.playConfirm();
    } finally {
      clock.mockRestore();
    }
    await vi.waitFor(() => expect(starts).toHaveLength(1));
    expect(fetch).toHaveBeenCalledTimes(2);
  });

  it("keeps only the newest queued cue per channel, and fades the previous one",async () => {
    const {engine,starts,stops} = mixer();
    engine.playTick();
    engine.playCategory();
    engine.playNotify();
    await vi.waitFor(() => expect(starts).toHaveLength(2));
    engine.playBack();
    await vi.waitFor(() => expect(stops).toEqual([.02]));
    expect(starts).toHaveLength(3);
  });

  it("cruza duas músicas sem pico, sem voltar ao menu e sem reiniciar a mesma faixa", async () => {
    vi.useFakeTimers();
    const tracks: Track[] = [];
    class Track extends EventTarget {
      volume = 1;
      pause = vi.fn();
      play = async () => {};
      removeAttribute = vi.fn();
      load = vi.fn();
      constructor() { super(); tracks.push(this); }
    }
    vi.stubGlobal("Audio", Track);
    const engine = new SoundEngine();
    engine.startAmbientBgm();
    engine.playSoundbite("a", true);
    await vi.advanceTimersByTimeAsync(1100);
    engine.waitForNextTheme();
    await vi.advanceTimersByTimeAsync(850);
    const [menu, first] = tracks;
    expect(first.pause).not.toHaveBeenCalled();
    expect(menu.volume).toBe(0);
    engine.playSoundbite("b", true);
    const second = tracks[2];
    await vi.advanceTimersByTimeAsync(528);
    expect(first.volume).toBeCloseTo(.35 * AMBIENT_LEVEL / 2, 3);
    expect(second.volume).toBeCloseTo(first.volume, 2);
    expect(menu.volume).toBe(0);
    engine.setVolumes(.4, .2);
    expect(first.volume + second.volume).toBeCloseTo(.2 * AMBIENT_LEVEL, 6);
    await vi.advanceTimersByTimeAsync(580);
    expect(first.pause).toHaveBeenCalledOnce();
    engine.waitForNextTheme();
    engine.playSoundbite("b", true);
    await vi.advanceTimersByTimeAsync(1600);
    expect(tracks).toHaveLength(3);
    expect(menu.volume).toBe(0);
    engine.waitForNextTheme();
    await vi.advanceTimersByTimeAsync(2300);
    expect(menu.volume).toBeCloseTo(.2 * AMBIENT_LEVEL);
    expect(second.pause).toHaveBeenCalledOnce();
    expect(vi.getTimerCount()).toBe(0);
  });

  it("cancela a faixa pendente e silencia a mistura toda ao iniciar a partida", async () => {
    vi.useFakeTimers();
    const tracks: Track[] = [];
    class Track extends EventTarget {
      volume = 1;
      pause = vi.fn();
      play = async () => {};
      removeAttribute = vi.fn();
      load = vi.fn();
      constructor() { super(); tracks.push(this); }
    }
    vi.stubGlobal("Audio", Track);
    const engine = new SoundEngine();
    engine.startAmbientBgm();
    engine.playSoundbite("a", true);
    await vi.advanceTimersByTimeAsync(1100);
    engine.playSoundbite("b", true);
    engine.cancelPendingTheme();
    await vi.advanceTimersByTimeAsync(600);
    expect(tracks[1].pause).not.toHaveBeenCalled();
    expect(tracks[2].pause).toHaveBeenCalledOnce();
    engine.playSoundbite("c", true);
    await vi.advanceTimersByTimeAsync(500);
    engine.fadeOutAndRememberPosition();
    await vi.advanceTimersByTimeAsync(800);
    for (const track of tracks) expect(track.pause).toHaveBeenCalledOnce();
    expect(tracks[0].volume).toBe(0);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("resumes the music player and the menu track without cancelling each other's fade", async () => {
    vi.useFakeTimers();
    const players: FakeAudio[] = [];
    class FakeAudio extends EventTarget {
      volume = 1;
      currentTime = 12;
      pause = vi.fn();
      play = async () => {};
      removeAttribute = vi.fn();
      load = vi.fn();
      constructor() { super(); players.push(this); }
    }
    vi.stubGlobal("Audio", FakeAudio);
    const engine = new SoundEngine();
    engine.setVolumes(.7, .35);
    engine.startAmbientBgm();
    const music = new FakeAudio();
    music.volume = .6;
    engine.fadeOutAndRememberPosition(music as unknown as HTMLAudioElement);
    engine.fadeOutAndRememberPosition();
    await vi.advanceTimersByTimeAsync(400);
    // Game closed: the music service resumes its own element, then the store resumes the menu.
    engine.resumeExactPosition(music as unknown as HTMLAudioElement);
    engine.resumeExactPosition(undefined, 5);
    await vi.advanceTimersByTimeAsync(500);
    expect(music.volume).toBeCloseTo(.6, 5);
    expect(players[0].volume).toBeCloseTo(.35 * AMBIENT_LEVEL, 5);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("keeps the music player fading back in even when stopAmbientBgm, setVolumes or blend run", async () => {
    vi.useFakeTimers();
    class FakeAudio extends EventTarget {
      volume = .75;
      currentTime = 42;
      paused = false;
      pause = vi.fn(() => { this.paused = true; });
      play = vi.fn(async () => { this.paused = false; });
      removeAttribute = vi.fn();
      load = vi.fn();
    }
    vi.stubGlobal("Audio", FakeAudio);
    const engine = new SoundEngine();
    engine.setVolumes(1, .8);
    // Player stopped ambient BGM before the game, so customBgmAudio is null.
    engine.stopAmbientBgm();
    const music = new FakeAudio();

    engine.fadeOutAndRememberPosition(music as unknown as HTMLAudioElement);
    await vi.advanceTimersByTimeAsync(400);
    expect(music.paused).toBe(true);
    expect(music.volume).toBeCloseTo(.75, 5);

    // Game closes: musicService starts fading the player in from 0, then Shell.tsx calls
    // stopAmbientBgm() because playingMedia became true, and volume/theme helpers may also run.
    engine.resumeExactPosition(music as unknown as HTMLAudioElement);
    expect(music.volume).toBe(0);
    engine.stopAmbientBgm();
    engine.setVolumes(1, .4);
    engine.playSoundbite("theme.mp3", true);
    await vi.advanceTimersByTimeAsync(600);
    expect(music.paused).toBe(false);
    expect(music.currentTime).toBe(42);
    expect(music.volume).toBeCloseTo(.75, 5);
  });

  it("restores full player volume and separate position even if a game exits mid-fade-out", async () => {
    vi.useFakeTimers();
    class FakeAudio extends EventTarget {
      volume = 1;
      currentTime = 10;
      pause = vi.fn();
      play = vi.fn(async () => {});
      removeAttribute = vi.fn();
      load = vi.fn();
    }
    vi.stubGlobal("Audio", FakeAudio);
    const engine = new SoundEngine();
    engine.setVolumes(.7, .35);
    engine.startAmbientBgm();
    const music = new FakeAudio();
    music.volume = .6;
    music.currentTime = 55;

    // Fade out player and menu, then interrupt halfway through the 280 ms fade-out.
    engine.fadeOutAndRememberPosition(music as unknown as HTMLAudioElement);
    engine.fadeOutAndRememberPosition();
    await vi.advanceTimersByTimeAsync(120);
    expect(music.volume).toBeLessThan(.6);

    engine.resumeExactPosition(music as unknown as HTMLAudioElement);
    await vi.advanceTimersByTimeAsync(500);
    expect(music.currentTime).toBe(55);
    expect(music.volume).toBeCloseTo(.6, 5);

    // Starting another game mid-fade-in must ramp down from current volume without spiking louder,
    // and still restore the full target volume (.6) on pause and next resume.
    engine.fadeOutAndRememberPosition(music as unknown as HTMLAudioElement);
    await vi.advanceTimersByTimeAsync(400);
    engine.resumeExactPosition(music as unknown as HTMLAudioElement);
    await vi.advanceTimersByTimeAsync(80); // 2/10 of fade-in -> volume = 0.12
    const midVol = music.volume;
    expect(midVol).toBeCloseTo(.12, 5);
    engine.fadeOutAndRememberPosition(music as unknown as HTMLAudioElement);
    await vi.advanceTimersByTimeAsync(35); // first tick of fade-out must go DOWN from 0.12
    expect(music.volume).toBeLessThan(midVol);
    await vi.advanceTimersByTimeAsync(350);
    expect(music.volume).toBeCloseTo(.6, 5);
  });

  it("holds the quieter music level through ducking, handoff and mute", async () => {
    vi.useFakeTimers();
    const players: FakeAudio[] = [];
    class FakeAudio extends EventTarget {
      volume = 1;
      currentTime = 12;
      pause = vi.fn();
      play = async () => {};
      removeAttribute = vi.fn();
      load = vi.fn();
      constructor() { super(); players.push(this); }
    }
    vi.stubGlobal("Audio",FakeAudio);
    const engine = new SoundEngine();
    engine.setVolumes(.7,.35);
    engine.startAmbientBgm();
    expect(players[0].volume).toBeCloseTo(.35 * .24);
    engine.playSoundbite("test.ogg");
    expect(players[1].volume).toBeCloseTo(.7 * .8 * EFFECT_LEVEL);
    expect(players[0].volume).toBeCloseTo(.35 * AMBIENT_LEVEL / 4);
    engine.setVolumes(.4,.2);
    expect(players[1].volume).toBeCloseTo(.4 * .8 * EFFECT_LEVEL);
    expect(players[0].volume).toBeCloseTo(.2 * AMBIENT_LEVEL / 4);
    players[1].dispatchEvent(new Event("ended"));
    expect(players[0].volume).toBeCloseTo(.2 * AMBIENT_LEVEL);
    engine.fadeOutAndRememberPosition();
    vi.advanceTimersByTime(400);
    engine.resumeExactPosition();
    vi.advanceTimersByTime(450);
    expect(players[0].volume).toBeCloseTo(.2 * AMBIENT_LEVEL);
    engine.setVolumes(0,.35);
    engine.playSoundbite("theme.mp3", true);
    expect(players[2].volume).toBe(0);
    await vi.advanceTimersByTimeAsync(1100);
    expect(players[2].volume).toBeCloseTo(.35 * AMBIENT_LEVEL);
    expect(players[0].volume).toBe(0);
    players[2].dispatchEvent(new Event("ended"));
    await vi.advanceTimersByTimeAsync(760);
    expect(players[0].volume).toBeCloseTo(.35 * AMBIENT_LEVEL);
    engine.playSoundbite("theme.mp3", true);
    engine.setVolumes(0,0);
    expect(players[3].pause).toHaveBeenCalled();
    engine.playSoundbite("muted.ogg");
    engine.startAmbientBgm();
    expect(players).toHaveLength(4);
    expect(players[0].pause).toHaveBeenCalled();
  });
});

describe("identidade sonora do menu", () => {
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("reserva um som para cada gesto e separa confirmação de conquistas", () => {
    expect(new Set(Object.values(PACK_BGM)).size).toBe(PACKS.length);
    for (const pack of PACKS) {
      expect(new Set(CUES.map(cue => sampleFor(pack, cue))).size).toBe(CUES.length);
    }
    for (const cue of ["tick", "confirm", "back", "open", "close", "category"] as const) {
      expect(new Set(PACKS.map(pack => sampleFor(pack, cue))).size).toBe(PACKS.length);
    }
  });

  function menus() {
    vi.useFakeTimers();
    const tracks: Menu[] = [];
    class Menu extends EventTarget {
      volume = 1;
      loop = false;
      play = vi.fn(async () => {});
      pause = vi.fn();
      removeAttribute = vi.fn();
      load = vi.fn();
      url: string;
      constructor(url: string) { super(); this.url = url; tracks.push(this); }
    }
    vi.stubGlobal("Audio", Menu);
    const engine = new SoundEngine();
    engine.startAmbientBgm();
    const change = (pack: SoundPack) => {
      engine.setSoundPack(pack, false);
      engine.startAmbientBgm();
    };
    return { engine, tracks, change };
  }

  it("cruza dois arranjos com o mesmo controle de volume e preserva a nova faixa", async () => {
    const { engine, tracks, change } = menus();
    change("orbit");
    change("orbit");
    expect(tracks).toHaveLength(2);
    const [a,b] = tracks;
    expect(b.url).toBe(PACK_BGM.orbit);
    expect(b.loop).toBe(true);
    expect(b.volume).toBe(0);
    await vi.advanceTimersByTimeAsync(336);
    expect(a.volume).toBeCloseTo(b.volume, 2);
    engine.setVolumes(.45,.17);
    expect(a.volume+b.volume).toBeCloseTo(.17*AMBIENT_LEVEL, 6);
    await vi.advanceTimersByTimeAsync(400);
    expect(a.pause).toHaveBeenCalledOnce();
    expect(b.volume).toBeCloseTo(.17*AMBIENT_LEVEL, 6);
    expect(vi.getTimerCount()).toBe(0);
    change("orbit");
    expect(tracks).toHaveLength(2);
  });

  it("cancela trocas pendentes, recupera o menu após erro e silencia ambas as faixas", async () => {
    const { engine, tracks, change } = menus();
    change("lumen");
    change("orbit");
    expect(tracks[1].pause).toHaveBeenCalledOnce();
    await vi.advanceTimersByTimeAsync(150);
    tracks[2].dispatchEvent(new Event("error"));
    expect(tracks[0].volume).toBeCloseTo(.35*AMBIENT_LEVEL, 6);
    expect(tracks[2].pause).toHaveBeenCalledOnce();
    change("vita");
    await vi.advanceTimersByTimeAsync(240);
    engine.setVolumes(0,0);
    await vi.advanceTimersByTimeAsync(900);
    for (const track of tracks) expect(track.pause).toHaveBeenCalledOnce();
    expect(vi.getTimerCount()).toBe(0);
  });

  it("keeps one smooth ramp when the menu changes during resume", async () => {
    const { engine, tracks, change } = menus();
    engine.fadeOutAndRememberPosition();
    await vi.advanceTimersByTimeAsync(320);
    engine.resumeExactPosition(undefined, 5);
    await vi.advanceTimersByTimeAsync(80);
    const level = .35 * AMBIENT_LEVEL;
    expect(tracks[0].volume).toBeCloseTo(.2 * level, 5);
    change("classic");
    await vi.advanceTimersByTimeAsync(40);
    expect(tracks[0].volume).toBeCloseTo(.3 * level, 5);
    change("orbit");
    await vi.advanceTimersByTimeAsync(20);
    expect(vi.getTimerCount()).toBe(1);
    expect(tracks[0].volume + tracks[1].volume).toBeLessThan(.4 * level);
    await vi.advanceTimersByTimeAsync(700);
    expect(tracks[1].volume).toBeCloseTo(level, 5);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("respeita a música do jogo e encerra a troca ao entrar em espera", async () => {
    const { engine, tracks, change } = menus();
    engine.playSoundbite("game.mp3", true);
    await vi.advanceTimersByTimeAsync(1100);
    change("bubble");
    await vi.advanceTimersByTimeAsync(320);
    expect(tracks[0].volume + tracks[2].volume).toBe(0);
    engine.fadeOutAndRememberPosition();
    await vi.advanceTimersByTimeAsync(800);
    for (const track of tracks) expect(track.pause).toHaveBeenCalledOnce();
    expect(vi.getTimerCount()).toBe(0);
  });

  it("reaplica a faixa solicitada ao retomar após falha de lançamento durante a troca", async () => {
    const { engine, tracks, change } = menus();
    change("orbit");
    await vi.advanceTimersByTimeAsync(120);
    engine.fadeOutAndRememberPosition();
    await vi.advanceTimersByTimeAsync(320);
    engine.resumeExactPosition();
    await vi.advanceTimersByTimeAsync(700);
    expect(tracks).toHaveLength(3);
    expect(tracks[2].url).toBe(PACK_BGM.orbit);
    expect(tracks[2].volume).toBeCloseTo(.35 * AMBIENT_LEVEL, 5);
    expect(tracks[0].pause).toHaveBeenCalled();
    expect(vi.getTimerCount()).toBe(0);
    change("orbit");
    expect(tracks).toHaveLength(3);
    engine.fadeOutAndRememberPosition();
    await vi.advanceTimersByTimeAsync(320);
    engine.resumeExactPosition();
    await vi.advanceTimersByTimeAsync(440);
    expect(tracks).toHaveLength(3);
    expect(tracks[2].volume).toBeCloseTo(.35 * AMBIENT_LEVEL, 5);
    expect(vi.getTimerCount()).toBe(0);
  });
});
