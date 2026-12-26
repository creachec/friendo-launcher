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

export interface PlayModeFilter {
  id: string;
  label: string;
  /** Any of these tags matches. Empty = "no information yet". */
  any: PlayModeTag[];
}

export const PLAY_MODE_FILTERS: PlayModeFilter[] = [
  { id: "couch", label: "No sofá (local)", any: LOCAL },
  { id: "coop_local", label: "Co-op no sofá", any: ["coop_local"] },
  { id: "shared_screen", label: "Tela dividida ou compartilhada", any: ["shared_screen"] },
  { id: "pvp_local", label: "Competitivo no sofá", any: ["pvp_local"] },
  { id: "coop_any", label: "Co-op (local ou online)", any: ["coop", "coop_local", "coop_online"] },
  { id: "coop_online", label: "Co-op online", any: ["coop_online"] },
  { id: "pvp_online", label: "Competitivo online", any: ["pvp_online", "pvp"] },
  { id: "multiplayer", label: "Qualquer multijogador", any: MULTI },
  { id: "remote_play", label: "Remote Play Together", any: ["remote_play"] },
  { id: "single", label: "Para jogar sozinho", any: ["single"] },
  { id: "unknown", label: "Sem informação de modo", any: [] },
];

export const PLAYER_OPTIONS = [
  { id: "0", label: "Qualquer número" },
  { id: "2", label: "2 ou mais no sofá" },
  { id: "3", label: "3 ou mais no sofá" },
  { id: "4", label: "4 ou mais no sofá" },
];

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
  const upTo = max && max > 1 ? ` · até ${max}` : "";
  const out: string[] = [];
  if (tags.includes("coop_local")) out.push(`Co-op no sofá${upTo}`);
  else if (tags.includes("shared_screen")) out.push(`Tela compartilhada${upTo}`);
  if (tags.includes("pvp_local")) out.push(out.length ? "Competitivo no sofá" : `Competitivo no sofá${upTo}`);
  if (tags.includes("coop_online")) out.push("Co-op online");
  else if (tags.includes("coop") && !tags.includes("coop_local")) out.push("Co-op");
  if (tags.includes("pvp_online")) out.push("Competitivo online");
  if (tags.includes("mmo")) out.push("MMO");
  if (tags.includes("remote_play")) out.push("Remote Play Together");
  if (!out.length && tags.includes("single")) out.push("Um jogador");
  if (tags.includes("controller")) out.push("Controle completo");
  return out.slice(0, limit);
}
