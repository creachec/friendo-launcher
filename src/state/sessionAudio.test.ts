import { afterEach, describe, expect, it, vi } from "vitest";
import { soundEngine } from "../audio/soundEngine";
import type { AchievementRecord, ActiveGameSession, SessionRecap } from "../types";
import { activeSession, announceTrophies, completeSessionWithRecap, musicPlaying, pushNotification, sessionRecap, settings } from "./appStore";

const defaults = settings.value;
const first = {id:"first", hardcore:false} as AchievementRecord;
const last = {id:"last", hardcore:true} as AchievementRecord;
const recap = (sessionId:string) => ({sessionId, trophiesEarned:[first,last]} as SessionRecap);

describe("sons de conquistas", () => {
  afterEach(() => {
    vi.restoreAllMocks();
    settings.value = defaults;
    sessionRecap.value = null;
  });

  it("usa o Chirper escolhido para mensagens e convites e respeita o silêncio", () => {
    const play = vi.spyOn(soundEngine,"playChirper").mockImplementation(() => {});
    settings.value = {...defaults,profileChirperId:"sora",notificationsEnabled:true,notificationSoundEnabled:true,doNotDisturb:false};
    const n = {id:"dm:1",kind:"dm" as const,title:"Teste",body:"",timestamp:0,read:false,chirperId:"lyn"};
    pushNotification(n);
    pushNotification({...n,kind:"netplay_invite"});
    settings.value = {...settings.value,notificationSoundEnabled:false};
    pushNotification(n);
    settings.value = {...settings.value,notificationSoundEnabled:true,doNotDisturb:true};
    pushNotification(n);
    expect(play.mock.calls).toEqual([["sora"],["sora"]]);
  });

  it("toca uma vez por conquista e aceita a última verificação ao sair", () => {
    const sound = vi.spyOn(soundEngine,"playTrophy").mockImplementation(() => {});
    settings.value = {...defaults,allowMusicDuringStandby:true,notificationSoundEnabled:true,doNotDisturb:false};
    announceTrophies([first]);
    announceTrophies([first]);
    completeSessionWithRecap(recap("game-1"));
    completeSessionWithRecap(recap("game-1"));
    expect(sound.mock.calls).toEqual([[false],[true]]);
  });

  it.each([[true,true],[false,false]])("respeita Não perturbe e som das notificações", (doNotDisturb, notificationSoundEnabled) => {
    const sound = vi.spyOn(soundEngine,"playTrophy").mockImplementation(() => {});
    settings.value = {...defaults,allowMusicDuringStandby:true,notificationSoundEnabled,doNotDisturb};
    announceTrophies([first]);
    completeSessionWithRecap(recap("muted-"+doNotDisturb));
    expect(sound).not.toHaveBeenCalled();
  });

  it("retoma o player de música com volume após encerrar sessão mesmo com stopAmbientBgm do Shell", async () => {
    vi.useFakeTimers();
    const created: FakeAudio[] = [];
    class FakeAudio extends EventTarget {
      src = "";
      preload = "";
      volume = 1;
      currentTime = 0;
      duration = 180;
      paused = true;
      play = vi.fn(async () => {
        this.paused = false;
        this.dispatchEvent(new Event("play"));
      });
      pause = vi.fn(() => {
        this.paused = true;
        this.dispatchEvent(new Event("pause"));
      });
      removeAttribute = vi.fn(() => { this.src = ""; });
      load = vi.fn();
      constructor() { super(); created.push(this); }
    }
    vi.stubGlobal("Audio", FakeAudio);
    try {
      settings.value = { ...defaults, allowMusicDuringStandby: false, musicVolume: 0.75, bgmVolume: 0.5 };
      const music = await import("../media/musicService");
      music.playTrack({ id: "t1", title: "Faixa", artist: "", album: "", folderName: "", filePath: "/faixa.mp3", durationSec: 180, coverPath: null });
      const player = created[0];
      await Promise.resolve();
      player.currentTime = 33;
      expect(musicPlaying.value).toBe(true);

      // Game opens: musicService fades out and pauses the player.
      soundEngine.fadeOutAndRememberPosition();
      activeSession.value = { sessionId: "s-music", gameId: "g1", gameTitle: "Jogo", provider: "steam", platformId: "pc_steam", startedAt: 0, elapsedMs: 0, standbyActive: true, standbyRssMb: 0, achievementsAtStart: 0, achievementsNow: 0, screenshotsCount: 0, missedAlertsCount: 0, modoGamerActive: false };
      await vi.advanceTimersByTimeAsync(400);
      expect(player.paused).toBe(true);

      // Game closes: completeSessionWithRecap clears activeSession (resuming player) and Shell reacts by stopping ambient BGM.
      completeSessionWithRecap({ sessionId: "s-music", gameId: "g1", gameTitle: "Jogo", platformLabel: "Steam", startedAt: 0, endedAt: 1000, durationMs: 1000, totalPlayTimeMs: 1000, newScreenshots: [], trophiesEarned: [], missedAlertsCount: 0, resumeMusicTimestampSec: 0 });
      soundEngine.stopAmbientBgm();
      await vi.advanceTimersByTimeAsync(500);

      expect(player.paused).toBe(false);
      expect(player.currentTime).toBe(33);
      expect(player.volume).toBeCloseTo(0.75, 5);

      // Volume changed mid-fade-out must still finish pausing and resume at the new volume.
      activeSession.value = { sessionId: "s-music-vol", gameId: "g1", gameTitle: "Jogo", provider: "steam", platformId: "pc_steam", startedAt: 0, elapsedMs: 0, standbyActive: true, standbyRssMb: 0, achievementsAtStart: 0, achievementsNow: 0, screenshotsCount: 0, missedAlertsCount: 0, modoGamerActive: false };
      await vi.advanceTimersByTimeAsync(100);
      settings.value = { ...settings.value, musicVolume: 0.4 };
      expect(player.paused).toBe(true);
      completeSessionWithRecap({ sessionId: "s-music-vol", gameId: "g1", gameTitle: "Jogo", platformLabel: "Steam", startedAt: 0, endedAt: 2000, durationMs: 2000, totalPlayTimeMs: 2000, newScreenshots: [], trophiesEarned: [], missedAlertsCount: 0, resumeMusicTimestampSec: 0 });
      await vi.advanceTimersByTimeAsync(500);
      expect(player.paused).toBe(false);
      expect(player.currentTime).toBe(33);
      expect(player.volume).toBeCloseTo(0.4, 5);
      music.stopMusic();
    } finally {
      activeSession.value = null;
      vi.useRealTimers();
      vi.unstubAllGlobals();
    }
  });
});
