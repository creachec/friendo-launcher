export type ArtworkSlot = "cover" | "hero" | "logo" | "banner" | "icon";

export interface SteamGridGameCandidate {
  id: number;
  name?: string;
  verified?: boolean;
}

export interface IgdbCompanyLink {
  developer?: boolean;
  publisher?: boolean;
  company?: { name?: string };
}

export interface IgdbGameCandidate {
  id: number;
  name?: string;
  summary?: string;
  storyline?: string;
  category?: number;
  game_type?: number | { id?: number; type?: string };
  total_rating?: number;
  total_rating_count?: number;
  aggregated_rating?: number;
  rating?: number;
  first_release_date?: number;
  cover?: { image_id?: string };
  artworks?: Array<{ image_id?: string; width?: number; height?: number }>;
  screenshots?: Array<{ image_id?: string }>;
  genres?: Array<{ name?: string }>;
  involved_companies?: IgdbCompanyLink[];
  platforms?: Array<{ name?: string; abbreviation?: string }>;
  videos?: Array<{ name?: string; video_id?: string }>;
  game_modes?: Array<{ name?: string }>;
  multiplayer_modes?: IgdbMultiplayerMode[];
}

export interface IgdbMultiplayerMode {
  offlinecoop?: boolean;
  offlinecoopmax?: number;
  offlinemax?: number;
  onlinecoop?: boolean;
  onlinemax?: number;
  splitscreen?: boolean;
}

/** Same tags and order as the launcher's `scrapers/play_modes.rs`. */
export const PLAY_MODE_TAGS = [
  "single", "multiplayer", "coop", "coop_local", "coop_online", "shared_screen",
  "pvp", "pvp_local", "pvp_online", "mmo", "remote_play", "controller",
] as const;

/** IGDB `game_modes` + `multiplayer_modes` → play-mode tags and most players on one machine. */
export function igdbPlayModes(game: IgdbGameCandidate): { playModes: string[]; maxLocalPlayers: number | null } {
  const tags = new Set<string>();
  for (const m of game.game_modes ?? []) {
    const name = (m.name ?? "").toLowerCase();
    if (name.includes("single")) tags.add("single");
    else if (name.includes("massively") || name.includes("mmo")) tags.add("mmo");
    else if (name.includes("co-op") || name.includes("cooperative")) tags.add("coop");
    else if (name.includes("split")) tags.add("shared_screen");
    else if (name.includes("multiplayer") || name.includes("battle royale")) tags.add("multiplayer");
  }
  let maxLocal: number | null = null;
  for (const m of game.multiplayer_modes ?? []) {
    if (m.offlinecoop) tags.add("coop_local");
    if (m.onlinecoop) tags.add("coop_online");
    if (m.splitscreen) tags.add("shared_screen");
    const local = Math.max(m.offlinecoopmax ?? 0, m.offlinemax ?? 0);
    if (local > 1) {
      maxLocal = Math.max(maxLocal ?? 0, Math.min(64, local));
      if (!m.offlinecoop) tags.add("pvp_local");
    }
    if ((m.onlinemax ?? 0) > 1 && !m.onlinecoop) tags.add("pvp_online");
  }
  return { playModes: PLAY_MODE_TAGS.filter((t) => tags.has(t)), maxLocalPlayers: maxLocal };
}

const ALLOWED_MEDIA_HOSTS = new Set([
  "cdn2.steamgriddb.com",
  "cdn.steamgriddb.com",
  "images.igdb.com",
]);

const YOUTUBE_ID_RE = /^[A-Za-z0-9_-]{6,20}$/;

const ROM_FILE_EXT_RE =
  /\.(?:iso|chd|nsp|xci|rvz|wbfs|sfc|smc|nes|z64|n64|v64|gba|gbc|gb|nds|3ds|cia|bin|cue|pbp|cso|zip|7z|rar|rom|md|smd|gen|sms|gg|pce|gdi|cdi|wad)$/i;

const ROM_TAG_TOKEN_RE =
  /^(?:usa|us|eur|europe|jpn|japan|world|asia|aus|australia|bra|brazil|kor|korea|chn|china|twn|taiwan|uk|fra|france|ger|germany|spa|spain|ita|italy|ned|netherlands|swe|sweden|can|canada|en|pt|pt-br|fr|de|es|it|ja|jp|ko|zh|ru|pl|nl|sv|no|da|fi|rev(?:\s+[a-z](?![a-z])|[\s.]+\d+(?:\.\d+)*|\d+(?:\.\d+)*)|v\d+(?:\.\d+)*[a-z]?|disc\s*\d+(?:\s*of\s*\d+)?|disk\s*\d+(?:\s*of\s*\d+)?|cd\s*\d+|beta(?:\s*\d+)?|proto(?:\s*\d+)?|demo|sample|unl|unlicensed|pirate|ntsc(?:-u|-j)?|pal|snes|nes|gba|gbc|gb|nds|psx|ps1|ps2|!|!p|[abfhopt]\d*|[uejw]|m\d+|t[+-][a-z0-9.]+)$/i;

const PLATFORM_ALIASES = new Map<string, readonly string[]>([
  ["pc", ["pc (microsoft windows)", "windows", "pc", "dos"]],
  ["steam", ["pc (microsoft windows)", "windows", "pc"]],
  ["epic", ["pc (microsoft windows)", "windows", "pc"]],
  ["xbox", ["xbox", "xbox 360", "xbox one", "xbox series x|s", "pc (microsoft windows)", "windows", "pc"]],
  ["gog", ["pc (microsoft windows)", "windows", "pc", "dos"]],
  ["ea", ["pc (microsoft windows)", "windows", "pc"]],
  ["ubisoft", ["pc (microsoft windows)", "windows", "pc"]],
  ["riot", ["pc (microsoft windows)", "windows", "pc"]],
  ["battlenet", ["pc (microsoft windows)", "windows", "pc"]],
  ["ps1", ["playstation", "ps1", "psx"]],
  ["psx", ["playstation", "ps1", "psx"]],
  ["ps2", ["playstation 2", "ps2"]],
  ["ps3", ["playstation 3", "ps3"]],
  ["psp", ["playstation portable", "psp"]],
  ["psvita", ["playstation vita", "ps vita", "vita"]],
  ["nes", ["nintendo entertainment system", "nes", "family computer", "famicom"]],
  ["snes", ["super nintendo entertainment system", "snes", "super famicom"]],
  ["n64", ["nintendo 64", "n64"]],
  ["gc", ["nintendo gamecube", "gamecube", "ngc"]],
  ["gamecube", ["nintendo gamecube", "gamecube", "ngc"]],
  ["wii", ["wii", "nintendo wii"]],
  ["wiiu", ["wii u", "wiiu"]],
  ["switch", ["nintendo switch", "switch"]],
  ["gb", ["game boy", "gb"]],
  ["gbc", ["game boy color", "gbc"]],
  ["gba", ["game boy advance", "gba"]],
  ["nds", ["nintendo ds", "nds"]],
  ["3ds", ["nintendo 3ds", "3ds"]],
  ["genesis", ["sega mega drive/genesis", "genesis", "mega drive"]],
  ["megadrive", ["sega mega drive/genesis", "genesis", "mega drive"]],
  ["saturn", ["sega saturn", "saturn"]],
  ["dreamcast", ["dreamcast", "dc"]],
  ["arcade", ["arcade"]],
]);

function isRomTagGroup(inner: string): boolean {
  const trimmed = inner.trim();
  if (!trimmed) return false;
  if (ROM_TAG_TOKEN_RE.test(trimmed)) return true;
  const parts = trimmed
    .split(/[,+/|]+/)
    .map((p) => p.trim())
    .filter(Boolean);
  if (parts.length === 0) return false;
  return parts.every((part) => ROM_TAG_TOKEN_RE.test(part));
}

export function cleanTitle(raw: string): string {
  const withoutExt = raw.trim().replace(ROM_FILE_EXT_RE, "");
  const withoutTags = withoutExt.replace(/\s*(?:\(([^()]*)\)|\[([^\[\]]*)\])/g, (full, paren, bracket) => {
    const inner = typeof paren === "string" ? paren : bracket;
    return isRomTagGroup(inner) ? " " : full;
  });
  const base = withoutTags
    .replace(/[™®©]/g, "")
    .replace(/[_]+/g, " ")
    .replace(/\s+/g, " ")
    .trim();
  // Strip dotted trailing ROM version tags like "v1.0" or "v1.2.3" while preserving
  // Roman numerals ("GTA V") and numeric V-sequels ("Danganronpa V3", "Custom Robo V2").
  const words = base.split(" ");
  while (words.length > 1) {
    const last = words[words.length - 1];
    if (/^v\d+\.\d+(?:\.\d+)*[a-z]?$/i.test(last)) {
      words.pop();
      continue;
    }
    break;
  }
  return words.join(" ");
}

export function normalizeTitle(raw: string): string {
  return cleanTitle(raw)
    .normalize("NFKC")
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .normalize("NFC")
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, " ")
    .trim();
}

export function escapeApicalypseSearch(raw: string): string {
  return cleanTitle(raw)
    .replace(/["\\;\r\n\t\x00-\x1f]/g, " ")
    .replace(/\s+/g, " ")
    .trim()
    .slice(0, 100);
}

export function isAllowedMediaUrl(raw?: string | null): raw is string {
  if (!raw || typeof raw !== "string") return false;
  try {
    const u = new URL(raw);
    return u.protocol === "https:" && ALLOWED_MEDIA_HOSTS.has(u.hostname.toLowerCase());
  } catch {
    return false;
  }
}

export function sanitizeYoutubeVideoId(raw?: string | null): string | null {
  if (!raw || typeof raw !== "string") return null;
  const trimmed = raw.trim();
  return YOUTUBE_ID_RE.test(trimmed) ? trimmed : null;
}

export function scoreTitleMatch(query: string, candidate: string): number {
  const q = normalizeTitle(query);
  const c = normalizeTitle(candidate);
  if (!q || !c) return 0;
  if (q === c) return 180;

  let score = 0;
  if (c.startsWith(q + " ") || c.startsWith(q)) {
    score += 75;
  } else if (c.includes(q)) {
    score += 55;
  } else if (q.includes(c)) {
    score += 45;
  }

  const qTokens = new Set(q.split(" ").filter(Boolean));
  const cTokens = new Set(c.split(" ").filter(Boolean));
  let inter = 0;
  for (const t of qTokens) {
    if (cTokens.has(t)) inter++;
  }
  const union = new Set([...qTokens, ...cTokens]).size || 1;
  score += Math.round((inter / union) * 60);

  const noiseWords = ["soundtrack", "ost", "artbook", "demo", "beta", "test server", "pts", "dlc", "season pass"];
  for (const w of noiseWords) {
    if (c.includes(w) && !q.includes(w)) {
      score -= 40;
    }
  }

  const extraLen = Math.max(0, c.length - q.length);
  score -= Math.min(20, Math.floor(extraLen / 6));
  return score;
}

export function pickBestSteamGridGame(
  games: SteamGridGameCandidate[],
  query: string,
): SteamGridGameCandidate | null {
  if (!games.length) return null;
  let best: SteamGridGameCandidate | null = null;
  let bestScore = -Infinity;
  for (let i = 0; i < games.length; i++) {
    const g = games[i];
    if (!g || typeof g.id !== "number") continue;
    let s = scoreTitleMatch(query, g.name ?? "");
    if (g.verified) s += 8;
    s -= i * 2;
    if (s > bestScore) {
      bestScore = s;
      best = g;
    }
  }
  return best;
}

function igdbTypeScore(game: IgdbGameCandidate): number {
  if (game.game_type && typeof game.game_type === "object" && typeof game.game_type.type === "string") {
    const t = game.game_type.type.toLowerCase();
    if (t === "main game") return 30;
    if (t === "remake" || t === "remaster" || t === "expanded game") return 20;
    if (t === "standalone expansion" || t === "port") return 8;
    if (t.includes("dlc") || t.includes("expansion") || t === "mod" || t === "pack" || t === "bundle" || t === "episode") {
      return -35;
    }
  }
  const cat = typeof game.game_type === "number" ? game.game_type : game.category;
  if (cat === 0) return 30;
  if (cat === 8 || cat === 9 || cat === 10) return 20;
  if (cat === 4 || cat === 11) return 8;
  if (cat === 1 || cat === 2 || cat === 3 || cat === 5 || cat === 6 || cat === 7 || cat === 13) return -35;
  return 0;
}

function normalizePlatformLabel(raw?: string | null): string {
  return (raw ?? "").trim().toLowerCase().replace(/\s+/g, " ");
}

function platformMatchBoost(game: IgdbGameCandidate, platform?: string | null): number {
  if (!platform || !game.platforms?.length) return 0;
  const key = platform.trim().toLowerCase().replace(/[^a-z0-9]/g, "");
  if (!key) return 0;
  const aliases = PLATFORM_ALIASES.get(key) ?? [normalizePlatformLabel(platform), key];
  const aliasSet = new Set(aliases.map(normalizePlatformLabel).filter(Boolean));
  const names = game.platforms
    .flatMap((p) => [normalizePlatformLabel(p.name), normalizePlatformLabel(p.abbreviation)])
    .filter(Boolean);
  for (const n of names) {
    if (aliasSet.has(n)) {
      return 25;
    }
  }
  return 0;
}

export function pickBestIgdbGame(
  games: IgdbGameCandidate[],
  query: string,
  platform?: string | null,
): IgdbGameCandidate | null {
  if (!games.length) return null;
  let best: IgdbGameCandidate | null = null;
  let bestScore = -Infinity;
  for (let i = 0; i < games.length; i++) {
    const g = games[i];
    if (!g || typeof g.id !== "number") continue;
    let s = scoreTitleMatch(query, g.name ?? "");
    s += igdbTypeScore(g);
    s += platformMatchBoost(g, platform);
    if (g.cover?.image_id) s += 8;
    if (g.summary) s += 6;
    if (typeof g.total_rating_count === "number" && g.total_rating_count > 0) {
      s += Math.min(18, Math.round(Math.log10(g.total_rating_count + 1) * 7));
    }
    s -= i;
    if (s > bestScore) {
      bestScore = s;
      best = g;
    }
  }
  return best;
}

export function pickBestDeveloper(companies?: IgdbCompanyLink[]): string | null {
  if (!companies?.length) return null;
  const dev = companies.find((c) => c.developer && c.company?.name?.trim());
  if (dev?.company?.name) return dev.company.name.trim();
  const pub = companies.find((c) => c.publisher && c.company?.name?.trim());
  if (pub?.company?.name) return pub.company.name.trim();
  const any = companies.find((c) => c.company?.name?.trim());
  return any?.company?.name?.trim() ?? null;
}

export function pickBestTrailer(videos?: Array<{ name?: string; video_id?: string }>): string | null {
  if (!videos?.length) return null;
  let bestId: string | null = null;
  let bestScore = -Infinity;
  for (const v of videos) {
    const vid = sanitizeYoutubeVideoId(v.video_id);
    if (!vid) continue;
    const name = (v.name ?? "").toLowerCase();
    let s = 10;
    if (name.includes("launch trailer")) s += 35;
    else if (name.includes("official trailer")) s += 30;
    else if (name.includes("gameplay trailer")) s += 26;
    else if (name.includes("trailer")) s += 20;
    else if (name.includes("teaser")) s += 10;
    if (name.includes("dev diary") || name.includes("interview") || name.includes("soundtrack")) s -= 15;
    if (s > bestScore) {
      bestScore = s;
      bestId = vid;
    }
  }
  return bestId ? `https://www.youtube.com/watch?v=${bestId}` : null;
}

export function pickIgdbRating(game: IgdbGameCandidate): number | null {
  const raw =
    typeof game.total_rating === "number"
      ? game.total_rating
      : typeof game.aggregated_rating === "number"
        ? game.aggregated_rating
        : typeof game.rating === "number"
          ? game.rating
          : null;
  if (raw === null || !Number.isFinite(raw)) return null;
  const rounded = Math.round(raw);
  return rounded >= 1 && rounded <= 100 ? rounded : null;
}