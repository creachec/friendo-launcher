import { t, type TranslationKey } from "../i18n";
import type { GameRecord } from "../types";

// ============================================================================
// Play modes: how a game can be played. Tags come from the backend
// (`src-tauri/src/scrapers/play_modes.rs`): Steam store categories or IGDB.
// Filters group the tags the way people think on the couch.
// ============================================================================

export type PlayModeTag =
  | "single" | "multiplayer" | "coop" | "coop_local" | "coop_online" | "shared_screen"
  | "pvp" | "pvp_local" | "pvp_online" | "mmo" | "remote_play" | "controller";

const LOCAL: PlayModeTag[] = ["coop_local", "pvp_local", "shared_screen"];
const MULTI: PlayModeTag[] = [
  "multiplayer", "coop", "coop_local", "coop_online", "shared_screen", "pvp", "pvp_local", "pvp_online", "mmo", "remote_play",
];

/** Two or more people on the same PC. */
export const hasLocalPlay = (g: GameRecord): boolean => (g.maxLocalPlayers ?? 0) >= 2 || (g.playModes ?? []).some((m) => (LOCAL as string[]).includes(m));

export interface PlayModeFilter {
  id: string;
  labelKey: TranslationKey;
  /** Resolved label in the current locale. */
  readonly label: string;
  /** Any of these tags matches. Empty = "no information yet". */
  any: PlayModeTag[];
}

function makeFilter(id: string, labelKey: TranslationKey, any: PlayModeTag[]): PlayModeFilter {
  return {
    id,
    labelKey,
    get label() {
      return t(labelKey);
    },
    any,
  };
}

export const PLAY_MODE_FILTERS: PlayModeFilter[] = [
  makeFilter("couch", "playModes.filter.couch", LOCAL),
  makeFilter("coop_local", "playModes.filter.coop_local", ["coop_local"]),
  makeFilter("shared_screen", "playModes.filter.shared_screen", ["shared_screen"]),
  makeFilter("pvp_local", "playModes.filter.pvp_local", ["pvp_local"]),
  makeFilter("coop_any", "playModes.filter.coop_any", ["coop", "coop_local", "coop_online"]),
  makeFilter("coop_online", "playModes.filter.coop_online", ["coop_online"]),
  makeFilter("pvp_online", "playModes.filter.pvp_online", ["pvp_online", "pvp"]),
  makeFilter("multiplayer", "playModes.filter.multiplayer", MULTI),
  makeFilter("remote_play", "playModes.filter.remote_play", ["remote_play"]),
  makeFilter("single", "playModes.filter.single", ["single"]),
  makeFilter("unknown", "playModes.filter.unknown", []),
];

const PLAYER_OPTION_KEYS: Array<{ id: string; key: TranslationKey }> = [
  { id: "0", key: "playModes.players.0" },
  { id: "2", key: "playModes.players.2" },
  { id: "3", key: "playModes.players.3" },
  { id: "4", key: "playModes.players.4" },
];

export function playerOptions(): Array<{ id: string; label: string }> {
  return PLAYER_OPTION_KEYS.map((o) => ({ id: o.id, label: t(o.key) }));
}

export const PLAYER_OPTIONS = PLAYER_OPTION_KEYS.map((o) => ({
  id: o.id,
  get label() {
    return t(o.key);
  },
}));

export function playModes(g: GameRecord): string[] {
  return g.playModes ?? [];
}

export function matchesModeFilter(g: GameRecord, filterId: string | undefined): boolean {
  if (!filterId) return true;
  const filter = PLAY_MODE_FILTERS.find((f) => f.id === filterId);
  if (!filter) return true;
  const tags = playModes(g);
  if (!filter.any.length) return tags.length === 0;
  return filter.any.some((t) => tags.includes(t));
}

/**
 * At least `players` on one machine. Steam says "local multiplayer" but not how
 * many, so 2+ accepts any local mode; 3+ and 4+ need IGDB's player count.
 */
export function fitsPlayers(g: GameRecord, players: number | undefined): boolean {
  if (!players || players < 2) return true;
  const max = g.maxLocalPlayers ?? null;
  if (max !== null) return max >= players;
  return players === 2 && LOCAL.some((t) => playModes(g).includes(t));
}

export function hasControllerSupport(g: GameRecord): boolean {
  return g.provider === "emulator" || playModes(g).includes("controller");
}

/** The few modes worth a badge on the game page, most useful on the couch first. */
export function playModeBadges(g: GameRecord, limit = 3): string[] {
  const tags = playModes(g);
  const max = g.maxLocalPlayers;
  const upTo = max && max > 1 ? t("playModes.badge.upTo", { max }) : "";
  const out: string[] = [];
  if (tags.includes("coop_local")) out.push(`${t("playModes.badge.coopLocal")}${upTo}`);
  else if (tags.includes("shared_screen")) out.push(`${t("playModes.badge.sharedScreen")}${upTo}`);
  if (tags.includes("pvp_local")) out.push(out.length ? t("playModes.badge.pvpLocal") : `${t("playModes.badge.pvpLocal")}${upTo}`);
  if (tags.includes("coop_online")) out.push(t("playModes.badge.coopOnline"));
  else if (tags.includes("coop") && !tags.includes("coop_local")) out.push(t("playModes.badge.coop"));
  if (tags.includes("pvp_online")) out.push(t("playModes.badge.pvpOnline"));
  if (tags.includes("mmo")) out.push(t("playModes.badge.mmo"));
  if (tags.includes("remote_play")) out.push(t("playModes.badge.remotePlay"));
  if (!out.length && tags.includes("single")) out.push(t("playModes.badge.single"));
  if (tags.includes("controller")) out.push(t("playModes.badge.controller"));
  return out.slice(0, limit);
}
