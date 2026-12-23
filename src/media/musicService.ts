import { effect, signal } from "@preact/signals";
import type { MusicTrack } from "../types";
import * as api from "../api/tauri";
import { soundEngine } from "../audio/soundEngine";
import { activeSession, currentTrack, lyrics, musicPlaying, musicPositionSec, musicTracks, settings, smtc } from "../state/appStore";

// ============================================================================
// One music player for the whole launcher. The old player lived inside its
// view, so the song stopped when the screen closed. This module owns a single
// <audio>, keeps playing across screens, pauses (fading) when a game starts
// and resumes where it was when the game ends.
// ============================================================================

export const queue = signal<MusicTrack[]>([]);
export const durationSec = signal(0);
export const musicLoaded = signal(false);

let audio: HTMLAudioElement | null = null;
let pausedForGame = false;

function el(): HTMLAudioElement {
  if (audio) return audio;
  audio = new Audio();
  audio.preload = "auto";
  audio.volume = settings.value.musicVolume;
  audio.addEventListener("timeupdate", () => {
    musicPositionSec.value = audio!.currentTime;
  });
  audio.addEventListener("loadedmetadata", () => {
    durationSec.value = Number.isFinite(audio!.duration) ? audio!.duration : currentTrack.value?.durationSec ?? 0;
  });
  audio.addEventListener("play", () => (musicPlaying.value = true));
  audio.addEventListener("pause", () => (musicPlaying.value = false));
  audio.addEventListener("ended", () => next());
  audio.addEventListener("error", () => {
    musicPlaying.value = false;
  });
  return audio;
}

export async function loadLibrary(force = false): Promise<MusicTrack[]> {
  if (musicLoaded.value && !force) return musicTracks.value;
  const list = await api.scanMusic();
  musicTracks.value = list;
  musicLoaded.value = true;
  return list;
}

export function playTrack(track: MusicTrack, list?: MusicTrack[]): void {
  const a = el();
  if (list) queue.value = list;
  else if (!queue.value.some((t) => t.id === track.id)) queue.value = [track];
  currentTrack.value = track;
  lyrics.value = [];
  durationSec.value = track.durationSec;
  a.src = api.toAssetUrl(track.filePath) ?? track.filePath;
  a.currentTime = 0;
  soundEngine.cancelFade(a);
  a.volume = Math.max(0, Math.min(1, settings.peek().musicVolume));
  // The launcher's ambient music would fight the song.
  soundEngine.stopAmbientBgm();
  void a.play().catch(() => {});
  if (track.artist && track.title) {
    api
      .fetchLyrics(track.artist, track.title)
      .then((l) => {
        if (currentTrack.value?.id === track.id) lyrics.value = l;
      })
      .catch(() => {});
  }
}

export function togglePlay(): void {
  if (!currentTrack.value) {
    // Nothing loaded here: control the app that is playing (Spotify, browser...).
    if (smtc.value.available) void smtcAction("play_pause");
    return;
  }
  const a = el();
  if (a.paused) void a.play().catch(() => {});
  else a.pause();
}

export function next(): void {
  const list = queue.value;
  const cur = currentTrack.value;
  if (!cur || list.length === 0) {
    if (smtc.value.available) void smtcAction("next");
    return;
  }
  const i = list.findIndex((t) => t.id === cur.id);
  const nextTrack = list[(i + 1) % list.length];
  if (nextTrack) playTrack(nextTrack);
}

export function prev(): void {
  const a = el();
  if (!currentTrack.value) {
    if (smtc.value.available) void smtcAction("prev");
    return;
  }
  if (a.currentTime > 4) {
    a.currentTime = 0;
    return;
  }
  const list = queue.value;
  const i = list.findIndex((t) => t.id === currentTrack.value!.id);
  const p = list[(i - 1 + list.length) % list.length];
  if (p) playTrack(p);
}

export function seekBy(deltaSec: number): void {
  const a = el();
  if (!currentTrack.value) return;
  a.currentTime = Math.max(0, Math.min((durationSec.value || a.duration || 0) - 1, a.currentTime + deltaSec));
}

export function stopMusic(): void {
  pausedForGame = false;
  if (!audio) return;
  soundEngine.cancelFade(audio);
  audio.pause();
  audio.removeAttribute("src");
  currentTrack.value = null;
  musicPositionSec.value = 0;
}

export async function refreshSmtc(): Promise<void> {
  try {
    smtc.value = await api.getSmtcState();
  } catch {
    /* not available */
  }
}

export async function smtcAction(cmd: api.SmtcCommandKind): Promise<void> {
  try {
    smtc.value = await api.smtcCommand(cmd);
  } catch {
    /* not available */
  }
}

// Volume follows the settings.
let lastMusicVolume = settings.peek().musicVolume;
effect(() => {
  const v = Math.max(0, Math.min(1, settings.value.musicVolume));
  const changed = v !== lastMusicVolume;
  lastMusicVolume = v;
  if (!audio) return;
  if (changed) {
    // Changing volume during a standby fade-out must still finish pausing the track
    // while keeping the remembered position and new target volume for resume.
    const mustStayPaused = Boolean(activeSession.peek()) && !settings.peek().allowMusicDuringStandby && pausedForGame;
    soundEngine.cancelFade(audio, mustStayPaused);
    if (mustStayPaused) audio.pause();
  }
  audio.volume = v;
});

// A game starts: fade out and remember the position (unless the user wants
// music in standby). The game ends: resume from the same second.
effect(() => {
  const playing = Boolean(activeSession.value);
  if (!audio || !currentTrack.value) return;
  if (playing && !settings.value.allowMusicDuringStandby && !audio.paused) {
    pausedForGame = true;
    soundEngine.fadeOutAndRememberPosition(audio);
  } else if (!playing && pausedForGame) {
    pausedForGame = false;
    soundEngine.resumeExactPosition(audio);
  }
});

export function formatClock(sec: number): string {
  const s = Math.max(0, Math.floor(sec));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}
