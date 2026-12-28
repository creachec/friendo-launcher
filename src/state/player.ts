import { signal, effect, computed } from "@preact/signals";
import { useEffect } from "preact/hooks";
import * as api from "../api/tauri";
import { compareLocale, formatDateTime, formatNumber, isTranslationKey, t } from "../i18n";
import { profile, settings, sessionRecap } from "./appStore";
import type { GameRecord, GameAchievementsSummary } from "../types";

export interface PlayerIdentity {
  id: string;
  name: string;
  username: string;
  avatar?: string;
  banner?: string;
  decoration?: string;
  bio?: string;
  tag?: string;
  tagColor?: string;
  tagIcon?: string;
  accent?: string;
  border?: string;
  glow?: string;
  frameTop?: string;
  frameBottom?: string;
  effect?: string;
  plate?: string;
}
export interface VoiceGame {
  provider: string;
  external_id: string;
  name: string;
  icon?: string | null;
  total_ms: number | null;
  recent_ms?: number | null;
  last_played_at: number | null;
  achievements?: { earned?: number | null; total?: number | null } | null;
}
export interface PlaySession {
  name: string;
  ms: number;
  at: number;
  icon?: string;
  gameId?: string;
}
export interface PlayerSnapshot {
  local: PlaySession[];
  offline: boolean;
  voice: {
    player: PlayerIdentity;
    accounts: { provider: string; name: string; state: string; updated?: number }[];
    partial: boolean;
    hidden: boolean;
    current?: string;
    library: {
      total: number;
      items: VoiceGame[];
      summary: {
        total_ms: number;
        recent_ms: number;
        played: number;
        achievements_earned: number;
        achievements_total: number;
      } | null;
    } | null;
    stats: { games: number; ms: number; sessions: number } | null;
    history: PlaySession[] | null;
  } | null;
}
export interface VoiceTrophy {
  title: string;
  description?: string;
  icon?: string;
  unlocked: boolean;
  date?: number;
}
export const platforms: Record<string, string> = {
  steam: "Steam",
  xbox: "Xbox",
  playstation: "PlayStation",
  nintendo: "Nintendo",
  riot: "Riot Games",
  local: "Neste PC",
  retroachievements: "RetroAchievements",
  epic: "Epic Games",
};

export function platformDisplayName(id: string): string {
  if (id === "local") return t("provider.local");
  if (id === "xbox") return "Xbox";
  const key = `provider.${id}`;
  if (isTranslationKey(key)) return t(key);
  return platforms[id] || id;
}
const cache = signal<PlayerSnapshot | null>(null);
export const cachedVoice = computed(() => cache.value?.voice ?? null);
const pending = signal(false);
let expires = 0;
let generation = 0;
let owner = "";

function accountKey() {
  const p = profile.value;
  return JSON.stringify([
    p.userId,
    p.connectedFriendoVoice,
    settings.value.friendoVoiceApiUrl,
    settings.value.friendoVoiceMediaUrl,
    sessionRecap.value?.sessionId,
  ]);
}
// No localStorage or persistent copy of someone else's player profile.
effect(() => {
  const key = accountKey();
  if (owner === key) return;
  owner = key;
  generation++;
  expires = 0;
  cache.value = null;
  pending.value = false;
});

export async function loadPlayer(refresh = false) {
  if (pending.peek() || (!refresh && expires > Date.now())) return;
  const current = ++generation;
  pending.value = true;
  try {
    const next = await api.playerSnapshot(refresh);
    if (current !== generation) return;
    const p = profile.peek();
    if (next.voice && p.connectedFriendoVoice && p.userId !== "local_profile" && p.userId !== next.voice.player.id) {
      cache.value = { offline: true, voice: null, local: [] };
      return;
    }
    cache.value = next;
    expires = Date.now() + (next.offline || next.voice?.partial ? 15_000 : 120_000);
  } catch {
    if (current === generation) cache.value = { offline: true, voice: null, local: [] };
  } finally {
    if (current === generation) pending.value = false;
  }
}
export function usePlayer() {
  const key = accountKey();
  useEffect(() => {
    void loadPlayer();
  }, [key]);
  return { report: cache.value, busy: pending.value, refresh: () => void loadPlayer(true) };
}

export function activityDays(sessions: PlaySession[], now = new Date()) {
  const days = Array.from(
    { length: 15 },
    (_, i) => new Date(now.getFullYear(), now.getMonth(), now.getDate() + i - 13),
  );
  const bars = days.slice(0, 14).map((date) => ({ date, ms: 0 }));
  // Voice counts every registered session, even when no active time was measured.
  const recent = sessions.filter((s) => s.at >= +days[0] && s.at <= +now && s.ms >= 0).sort((a, b) => b.at - a.at);
  for (const item of recent) {
    const index = days.findIndex((date) => +date > item.at) - 1;
    if (bars[index]) bars[index].ms += item.ms;
  }
  return { bars, recent, total: bars.reduce((n, x) => n + x.ms, 0), active: bars.filter((x) => x.ms > 0).length };
}

export interface GameLine {
  key: string;
  name: string;
  provider: string;
  local?: GameRecord;
  remote?: VoiceGame;
  earned: number | null;
  total: number | null;
  ms: number;
  last: number;
  points?: number;
  mastered?: boolean;
}
export function localLines(games: GameRecord[], summaries: GameAchievementsSummary[]): GameLine[] {
  const byId = new Map(summaries.map((s) => [s.gameId, s]));
  return games
    .filter((g) => !g.hidden && g.provider !== "windows_app")
    .map((g) => {
      const s = byId.get(g.id);
      const total = s?.total || g.achievementsTotal || null;
      return {
        key: "pc:" + g.id,
        name: g.title,
        local: g,
        provider: s?.provider || g.provider,
        earned: total ? (s?.total ? s.unlocked : g.achievementsUnlocked) : null,
        total,
        ms: g.playTimeMs || 0,
        last: g.lastPlayedAt || 0,
        points: s?.pointsEarned,
        mastered: s?.masteredHardcore,
      };
    });
}
export function gameKey(g: VoiceGame) {
  return g.provider + ":" + g.external_id.toLowerCase();
}
function localKey(g: GameRecord) {
  if (g.platformId === "switch") {
    const id = [g.titleId, g.executablePath, g.launchArgs, g.providerGameId, ...(g.discPaths || [])]
      .join(" ")
      .match(/\b01[0-9a-f]{14}\b/i)?.[0];
    return id ? "nintendo:" + id.toLowerCase().slice(0, 13) + "000" : null;
  }
  const id = g.provider === "xbox" ? g.titleId : g.providerGameId;
  return id ? g.provider + ":" + id.toLowerCase() : null;
}
export function linkedGame(game: GameRecord, items: VoiceGame[]) {
  const key = localKey(game);
  return key ? items.find((g) => gameKey(g) === key) : undefined;
}
export function platformLines(items: VoiceGame[], local: GameRecord[]): GameLine[] {
  const idMap = new Map(local.filter((g) => !g.hidden).map((g) => [localKey(g), g]));
  return items.map((g) => {
    const key = gameKey(g);
    return {
      key,
      provider: g.provider,
      remote: g,
      name: g.name,
      local: idMap.get(key),
      earned: g.achievements?.earned ?? null,
      total: g.achievements?.total || null,
      ms: g.total_ms || 0,
      last: g.last_played_at || 0,
    };
  });
}
// Prefer platform IDs. Xbox and Switch without IDs can use one unambiguous match.
// Ignore stale platform fields saved under another account.
export function recentLines(games: GameRecord[], items: VoiceGame[], now = Date.now()) {
  const date = (n: number) => n > 0 && n <= now ? n : 0;
  const hidden = new Set(games.filter(g => g.hidden).map(localKey));
  const byName = new Map<string, GameLine | null>();
  const nameKey = (provider:string,title:string) => provider + ":" + title.toLowerCase().replace(/[^\p{L}\p{N}]/gu,"");
  const fallbackNames = new Map<string, number>();
  const aliasOf = (g: GameRecord) => nameKey(g.platformId === "switch" ? "nintendo" : g.provider,g.title);
  for (const game of games) {
    if (localKey(game)) continue;
    const alias = aliasOf(game);
    fallbackNames.set(alias, game.hidden ? Infinity : (fallbackNames.get(alias) || 0) + 1);
  }
  const rows = new Map<string, GameLine>();
  for (const line of platformLines(items, games)) {
    if (hidden.has(line.key) || line.key.startsWith("playstation:trophy:")) continue;
    const row = { ...line, last: date(line.last) };
    if (line.provider === "xbox" || line.provider === "nintendo") {
      const alias = nameKey(line.provider,line.name);
      if (fallbackNames.get(alias) === Infinity && !row.local) continue;
      byName.set(alias,byName.has(alias) || row.local ? null : row);
    }
    rows.set(line.key, row);
  }
  for (const line of localLines(games, [])) {
    const key = localKey(line.local!);
    const alias = aliasOf(line.local!);
    const remote = key ? rows.get(key) : fallbackNames.get(alias) === 1 ? byName.get(alias) : null;
    if (remote) {
      remote.local ??= line.local;
      remote.last = Math.max(remote.last, date(line.last));
      remote.ms = Math.max(remote.ms, line.ms);
    } else if (date(line.last)) rows.set(line.key, line);
  }
  return [...rows.values()].filter(g => g.last > 0)
    .sort((a,b) => b.last - a.last || compareLocale(a.name, b.name));
}

export function recentTime(line: GameLine) {
  if (!line.ms && line.remote && line.remote.total_ms == null) return "—";
  if (line.ms > 0 && line.ms < 60000) return t("common.lessThanOneMinShort");
  const minutes = Math.floor(line.ms / 60000);
  const hours = Math.floor(minutes / 60);
  return [
    hours ? t("common.hoursSpaceShort", { value: formatNumber(hours) }) : "",
    minutes % 60 || !hours ? t("common.minutesShort", { count: minutes % 60 }) : "",
  ].filter(Boolean).join(" ");
}

export function recentInfo(line: GameLine) {
  const platform = line.remote
    ? platformDisplayName(line.provider)
    : line.local?.platformLabel || (line.provider ? platformDisplayName(line.provider) : t("common.thisPc"));
  return platform + " · " + formatDateTime(line.last, { day:"2-digit", month:"2-digit", year:"2-digit", hour:"2-digit", minute:"2-digit" });
}

export function summarize(lines: GameLine[]) {
  return lines.reduce(
    (a, g) => {
      a.played += Number(g.ms > 0);
      a.total_ms += g.ms;
      a.achievements_earned += g.earned ?? 0;
      a.achievements_total += g.total ?? 0;
      return a;
    },
    { played: 0, total_ms: 0, recent_ms: 0, achievements_earned: 0, achievements_total: 0 },
  );
}
