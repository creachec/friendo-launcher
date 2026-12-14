import { afterEach, describe, expect, it, vi } from "vitest";
import { soundEngine } from "../audio/soundEngine";
import type { AchievementRecord, SessionRecap } from "../types";
import { pushNotification, announceTrophies, completeSessionWithRecap, sessionRecap, settings } from "./appStore";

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
});
