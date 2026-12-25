import {
  cleanTitle,
  escapeApicalypseSearch,
  isAllowedMediaUrl,
  pickBestDeveloper,
  pickBestIgdbGame,
  pickBestSteamGridGame,
  pickBestTrailer,
  pickIgdbRating,
  type ArtworkSlot,
  igdbPlayModes,
  type IgdbGameCandidate,
  type SteamGridGameCandidate,
} from "./scoring.ts";

export interface ProxyEnv {
  STEAMGRIDDB_API_KEY?: string;
  IGDB_CLIENT_ID?: string;
  IGDB_CLIENT_SECRET?: string;
  GOOGLE_DRIVE_CLIENT_ID?: string;
  GOOGLE_DRIVE_CLIENT_SECRET?: string;
  PROXY_DISABLED?: string;
  CACHE_TTL_METADATA_SECONDS?: string;
  CACHE_TTL_ARTWORK_SECONDS?: string;
  CACHE_TTL_EMPTY_SECONDS?: string;
  RATE_LIMIT_PER_MIN?: string;
}

export type FetchLike = (input: RequestInfo | URL, init?: RequestInit) => Promise<Response>;

export interface ProviderTimingOptions {
  now?: () => number;
  sleep?: (ms: number) => Promise<void>;
  igdbMinSpacingMs?: number;
  igdbRetry429Ms?: number;
}

export interface ArtworkChoice {
  id: string;
  url: string;
  thumb: string;
  width: number;
  height: number;
  source: "steamgriddb" | "igdb";
  style?: string;
  author?: string;
}

export interface SteamGridResult {
  steamGridDbId: number | null;
  boxArtUrl: string | null;
  heroUrl: string | null;
  logoUrl: string | null;
  bannerUrl: string | null;
  iconUrl: string | null;
  failed: boolean;
}

export interface SteamGridArtworkResult {
  steamGridDbId: number | null;
  items: ArtworkChoice[];
  failed: boolean;
}

export interface IgdbResult {
  igdbId: number | null;
  boxArtUrl: string | null;
  heroUrl: string | null;
  description: string | null;
  developer: string | null;
  releaseYear: string | null;
  genres: string[];
  screenshots: string[];
  trailerUrl: string | null;
  igdbRating: number | null;
  playModes: string[];
  maxLocalPlayers: number | null;
  artworkChoices: {
    cover: ArtworkChoice[];
    hero: ArtworkChoice[];
    banner: ArtworkChoice[];
  };
  failed: boolean;
}

interface SteamGridAssetRaw {
  id?: number;
  url?: string;
  thumb?: string;
  width?: number;
  height?: number;
  score?: number;
  style?: string;
  mime?: string;
  nsfw?: boolean;
  humor?: boolean;
  epilepsy?: boolean;
  author?: { name?: string };
}

interface CachedIgdbToken {
  clientId: string;
  token: string;
  expiresAtMs: number;
}

const DEFAULT_IGDB_MIN_SPACING_MS = 260;
const DEFAULT_IGDB_RETRY_429_MS = 350;

let cachedIgdbToken: CachedIgdbToken | null = null;
let igdbLastDispatchMs = 0;
let igdbPaceTail: Promise<void> = Promise.resolve();

function defaultSleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

export function resetProviderCachesForTests(): void {
  cachedIgdbToken = null;
  igdbLastDispatchMs = 0;
  igdbPaceTail = Promise.resolve();
}

function paceIgdbRequest(opts?: ProviderTimingOptions): Promise<void> {
  const minSpacing = opts?.igdbMinSpacingMs ?? DEFAULT_IGDB_MIN_SPACING_MS;
  if (minSpacing <= 0) return Promise.resolve();
  const nowFn = opts?.now ?? (() => Date.now());
  const sleepFn = opts?.sleep ?? defaultSleep;

  const task = igdbPaceTail.then(async () => {
    const now = nowFn();
    const waitMs = igdbLastDispatchMs + minSpacing - now;
    if (waitMs > 0) {
      await sleepFn(waitMs);
    }
    igdbLastDispatchMs = nowFn();
  });
  igdbPaceTail = task.catch(() => {});
  return task;
}

function isTransientFailure(status: number): boolean {
  return status === 0 || status === 429 || status >= 500 || status === 401 || status === 403;
}

async function fetchJsonSafe<T>(
  fetcher: FetchLike,
  url: string,
  init?: RequestInit,
): Promise<{ ok: boolean; status: number; data: T | null; failed: boolean }> {
  try {
    const resp = await fetcher(url, init);
    if (!resp.ok) {
      return {
        ok: false,
        status: resp.status,
        data: null,
        failed: isTransientFailure(resp.status),
      };
    }
    const data = (await resp.json()) as T;
    return { ok: true, status: resp.status, data, failed: false };
  } catch {
    return { ok: false, status: 0, data: null, failed: true };
  }
}

function rankSteamGridAssets(items: SteamGridAssetRaw[]): SteamGridAssetRaw[] {
  return items
    .filter((a) => !a.nsfw && !a.humor && !a.epilepsy && isAllowedMediaUrl(a.url))
    .sort((a, b) => {
      const aStatic = a.mime === "image/png" || a.mime === "image/jpeg" ? 1 : 0;
      const bStatic = b.mime === "image/png" || b.mime === "image/jpeg" ? 1 : 0;
      if (aStatic !== bStatic) return bStatic - aStatic;
      const scoreDiff = (b.score ?? 0) - (a.score ?? 0);
      if (scoreDiff !== 0) return scoreDiff;
      return (b.width ?? 0) * (b.height ?? 0) - (a.width ?? 0) * (a.height ?? 0);
    });
}

function toArtworkChoices(items: SteamGridAssetRaw[], limit: number): ArtworkChoice[] {
  const out: ArtworkChoice[] = [];
  const seen = new Set<string>();
  for (const raw of rankSteamGridAssets(items)) {
    if (!isAllowedMediaUrl(raw.url) || seen.has(raw.url)) continue;
    seen.add(raw.url);
    const thumb = isAllowedMediaUrl(raw.thumb) ? raw.thumb : raw.url;
    out.push({
      id: `sgdb-${raw.id ?? out.length + 1}`,
      url: raw.url,
      thumb,
      width: Number(raw.width ?? 0),
      height: Number(raw.height ?? 0),
      source: "steamgriddb",
      style: typeof raw.style === "string" ? raw.style : undefined,
      author: typeof raw.author?.name === "string" ? raw.author.name : undefined,
    });
    if (out.length >= limit) break;
  }
  return out;
}

export async function resolveSteamGridGameId(
  title: string,
  steamAppId: number | null,
  apiKey: string,
  fetcher: FetchLike,
): Promise<{ id: number | null; failed: boolean }> {
  const headers = { Authorization: `Bearer ${apiKey}` };
  let hadFailure = false;

  if (steamAppId && Number.isInteger(steamAppId) && steamAppId > 0) {
    const exact = await fetchJsonSafe<{ data?: { id?: number } }>(
      fetcher,
      `https://www.steamgriddb.com/api/v2/games/steam/${steamAppId}`,
      { headers },
    );
    if (exact.ok && typeof exact.data?.data?.id === "number") {
      return { id: exact.data.data.id, failed: false };
    }
    if (exact.failed) hadFailure = true;
  }

  const cleaned = cleanTitle(title);
  if (!cleaned) return { id: null, failed: hadFailure };

  const search = await fetchJsonSafe<{ data?: SteamGridGameCandidate[] }>(
    fetcher,
    `https://www.steamgriddb.com/api/v2/search/autocomplete/${encodeURIComponent(cleaned)}`,
    { headers },
  );
  if (!search.ok || !Array.isArray(search.data?.data)) {
    return { id: null, failed: hadFailure || search.failed };
  }
  const id = pickBestSteamGridGame(search.data.data, cleaned)?.id ?? null;
  return { id, failed: id === null ? hadFailure : false };
}

function steamGridSlotUrl(gid: number, slot: ArtworkSlot, limit: number): string {
  const safeLimit = Math.max(1, Math.min(24, limit));
  switch (slot) {
    case "cover":
      return `https://www.steamgriddb.com/api/v2/grids/game/${gid}?dimensions=600x900&nsfw=false&humor=false&limit=${safeLimit}`;
    case "banner":
      return `https://www.steamgriddb.com/api/v2/grids/game/${gid}?dimensions=460x215,920x430&nsfw=false&humor=false&limit=${safeLimit}`;
    case "hero":
      return `https://www.steamgriddb.com/api/v2/heroes/game/${gid}?nsfw=false&humor=false&limit=${safeLimit}`;
    case "logo":
      return `https://www.steamgriddb.com/api/v2/logos/game/${gid}?nsfw=false&humor=false&limit=${safeLimit}`;
    case "icon":
      return `https://www.steamgriddb.com/api/v2/icons/game/${gid}?nsfw=false&humor=false&limit=${safeLimit}`;
  }
}

async function fetchSteamGridSlotRaw(
  gid: number,
  slot: ArtworkSlot,
  limit: number,
  apiKey: string,
  fetcher: FetchLike,
): Promise<{ items: SteamGridAssetRaw[]; failed: boolean }> {
  const resp = await fetchJsonSafe<{ data?: SteamGridAssetRaw[] }>(
    fetcher,
    steamGridSlotUrl(gid, slot, limit),
    { headers: { Authorization: `Bearer ${apiKey}` } },
  );
  if (!resp.ok || !Array.isArray(resp.data?.data)) {
    return { items: [], failed: resp.failed };
  }
  return { items: resp.data.data, failed: false };
}

export async function fetchSteamGridMetadata(
  title: string,
  steamAppId: number | null,
  apiKey: string,
  fetcher: FetchLike,
): Promise<SteamGridResult> {
  const empty: SteamGridResult = {
    steamGridDbId: null,
    boxArtUrl: null,
    heroUrl: null,
    logoUrl: null,
    bannerUrl: null,
    iconUrl: null,
    failed: false,
  };
  if (!apiKey.trim()) return empty;

  const resolved = await resolveSteamGridGameId(title, steamAppId, apiKey, fetcher);
  if (!resolved.id) {
    return { ...empty, failed: resolved.failed };
  }
  const gid = resolved.id;

  const [covers, heroes, logos, banners, icons] = await Promise.all([
    fetchSteamGridSlotRaw(gid, "cover", 6, apiKey, fetcher),
    fetchSteamGridSlotRaw(gid, "hero", 6, apiKey, fetcher),
    fetchSteamGridSlotRaw(gid, "logo", 6, apiKey, fetcher),
    fetchSteamGridSlotRaw(gid, "banner", 6, apiKey, fetcher),
    fetchSteamGridSlotRaw(gid, "icon", 6, apiKey, fetcher),
  ]);

  const anySlotFailed = covers.failed || heroes.failed || logos.failed || banners.failed || icons.failed;

  return {
    steamGridDbId: gid,
    boxArtUrl: toArtworkChoices(covers.items, 1)[0]?.url ?? null,
    heroUrl: toArtworkChoices(heroes.items, 1)[0]?.url ?? null,
    logoUrl: toArtworkChoices(logos.items, 1)[0]?.url ?? null,
    bannerUrl: toArtworkChoices(banners.items, 1)[0]?.url ?? null,
    iconUrl: toArtworkChoices(icons.items, 1)[0]?.url ?? null,
    failed: anySlotFailed,
  };
}

export async function fetchSteamGridArtwork(
  title: string,
  slot: ArtworkSlot,
  steamAppId: number | null,
  limit: number,
  apiKey: string,
  fetcher: FetchLike,
): Promise<SteamGridArtworkResult> {
  if (!apiKey.trim()) return { steamGridDbId: null, items: [], failed: false };
  const resolved = await resolveSteamGridGameId(title, steamAppId, apiKey, fetcher);
  if (!resolved.id) return { steamGridDbId: null, items: [], failed: resolved.failed };
  const raw = await fetchSteamGridSlotRaw(resolved.id, slot, limit, apiKey, fetcher);
  return {
    steamGridDbId: resolved.id,
    items: toArtworkChoices(raw.items, limit),
    failed: raw.failed,
  };
}

async function getIgdbToken(
  clientId: string,
  clientSecret: string,
  fetcher: FetchLike,
  forceRefresh = false,
  opts?: ProviderTimingOptions,
): Promise<string | null> {
  const now = (opts?.now ?? (() => Date.now()))();
  if (
    !forceRefresh &&
    cachedIgdbToken &&
    cachedIgdbToken.clientId === clientId &&
    cachedIgdbToken.expiresAtMs > now + 300_000
  ) {
    return cachedIgdbToken.token;
  }

  const params = new URLSearchParams({
    client_id: clientId,
    client_secret: clientSecret,
    grant_type: "client_credentials",
  });
  const res = await fetchJsonSafe<{ access_token?: string; expires_in?: number }>(
    fetcher,
    `https://id.twitch.tv/oauth2/token?${params.toString()}`,
    { method: "POST" },
  );
  const token = res.data?.access_token?.trim();
  if (!res.ok || !token) return null;
  const expiresSec = typeof res.data?.expires_in === "number" ? res.data.expires_in : 3600;
  cachedIgdbToken = {
    clientId,
    token,
    expiresAtMs: now + Math.max(600, expiresSec) * 1000,
  };
  return token;
}

async function queryIgdbGames(
  escapedTitle: string,
  clientId: string,
  clientSecret: string,
  fetcher: FetchLike,
  opts?: ProviderTimingOptions,
): Promise<{ games: IgdbGameCandidate[]; failed: boolean }> {
  const body =
    `search "${escapedTitle}"; ` +
    "fields name,summary,storyline,game_type.type,total_rating,total_rating_count,aggregated_rating,rating,first_release_date," +
    "cover.image_id,artworks.image_id,artworks.width,artworks.height,screenshots.image_id," +
    "genres.name,involved_companies.developer,involved_companies.publisher,involved_companies.company.name," +
    "platforms.name,platforms.abbreviation,videos.name,videos.video_id," +
    "game_modes.name,multiplayer_modes.offlinecoop,multiplayer_modes.offlinecoopmax,multiplayer_modes.offlinemax," +
    "multiplayer_modes.onlinecoop,multiplayer_modes.onlinemax,multiplayer_modes.splitscreen; " +
    "limit 10;";

  let retriedAuth = false;
  let retried429 = false;
  const sleepFn = opts?.sleep ?? defaultSleep;
  const retry429Ms = opts?.igdbRetry429Ms ?? DEFAULT_IGDB_RETRY_429_MS;

  for (let attempt = 0; attempt < 3; attempt++) {
    const token = await getIgdbToken(clientId, clientSecret, fetcher, retriedAuth && attempt === 1, opts);
    if (!token) return { games: [], failed: true };
    await paceIgdbRequest(opts);
    const resp = await fetchJsonSafe<IgdbGameCandidate[]>(fetcher, "https://api.igdb.com/v4/games", {
      method: "POST",
      headers: {
        "Client-ID": clientId,
        Authorization: `Bearer ${token}`,
        "Content-Type": "text/plain",
      },
      body,
    });
    if (resp.status === 401 && !retriedAuth) {
      retriedAuth = true;
      cachedIgdbToken = null;
      continue;
    }
    if (resp.status === 429 && !retried429) {
      retried429 = true;
      if (retry429Ms > 0) await sleepFn(retry429Ms);
      continue;
    }
    if (resp.ok && Array.isArray(resp.data)) {
      return { games: resp.data, failed: false };
    }
    return { games: [], failed: resp.failed || !resp.ok };
  }
  return { games: [], failed: true };
}

function igdbImg(size: string, imageId?: string | null): string | null {
  if (!imageId || !/^[a-zA-Z0-9_-]{4,40}$/.test(imageId)) return null;
  return `https://images.igdb.com/igdb/image/upload/${size}/${imageId}.jpg`;
}

export async function fetchIgdbMetadata(
  title: string,
  platform: string | null,
  clientId: string,
  clientSecret: string,
  fetcher: FetchLike,
  opts?: ProviderTimingOptions,
): Promise<IgdbResult> {
  const empty: IgdbResult = {
    igdbId: null,
    boxArtUrl: null,
    heroUrl: null,
    description: null,
    developer: null,
    releaseYear: null,
    genres: [],
    screenshots: [],
    trailerUrl: null,
    igdbRating: null,
    playModes: [],
    maxLocalPlayers: null,
    artworkChoices: { cover: [], hero: [], banner: [] },
    failed: false,
  };
  if (!clientId.trim() || !clientSecret.trim()) return empty;

  const escaped = escapeApicalypseSearch(title);
  if (!escaped) return empty;

  const query = await queryIgdbGames(escaped, clientId, clientSecret, fetcher, opts);
  if (query.failed) return { ...empty, failed: true };

  const best = pickBestIgdbGame(query.games, title, platform);
  if (!best) return empty;

  const coverUrl = igdbImg("t_cover_big_2x", best.cover?.image_id);
  const coverThumb = igdbImg("t_cover_big", best.cover?.image_id);

  const artworks = [...(best.artworks ?? [])].sort((a, b) => {
    const aWide = (a.width ?? 0) >= (a.height ?? 0) ? 1 : 0;
    const bWide = (b.width ?? 0) >= (b.height ?? 0) ? 1 : 0;
    if (aWide !== bWide) return bWide - aWide;
    return (b.width ?? 0) * (b.height ?? 0) - (a.width ?? 0) * (a.height ?? 0);
  });

  const heroChoices: ArtworkChoice[] = [];
  for (const a of artworks.slice(0, 6)) {
    const url = igdbImg("t_1080p", a.image_id);
    const thumb = igdbImg("t_screenshot_med", a.image_id);
    if (url && thumb) {
      heroChoices.push({
        id: `igdb-art-${a.image_id}`,
        url,
        thumb,
        width: Number(a.width ?? 1920),
        height: Number(a.height ?? 1080),
        source: "igdb",
        style: "official",
      });
    }
  }

  const screenshots: string[] = [];
  for (const s of (best.screenshots ?? []).slice(0, 8)) {
    const url = igdbImg("t_1080p", s.image_id);
    const thumb = igdbImg("t_screenshot_med", s.image_id);
    if (url) {
      screenshots.push(url);
      if (heroChoices.length < 8 && thumb) {
        heroChoices.push({
          id: `igdb-shot-${s.image_id}`,
          url,
          thumb,
          width: 1920,
          height: 1080,
          source: "igdb",
          style: "screenshot",
        });
      }
    }
  }

  const coverChoices: ArtworkChoice[] =
    coverUrl && coverThumb
      ? [
          {
            id: `igdb-cover-${best.cover?.image_id}`,
            url: coverUrl,
            thumb: coverThumb,
            width: 528,
            height: 748,
            source: "igdb",
            style: "official",
          },
        ]
      : [];

  let releaseYear: string | null = null;
  if (typeof best.first_release_date === "number" && Number.isFinite(best.first_release_date)) {
    const dt = new Date(best.first_release_date * 1000);
    if (!Number.isNaN(dt.getTime())) {
      const yr = dt.getUTCFullYear();
      if (yr >= 1950 && yr <= 2100) releaseYear = String(yr);
    }
  }

  const description = best.summary?.trim() || best.storyline?.trim() || null;
  const genres = (best.genres ?? [])
    .map((g) => g.name?.trim() ?? "")
    .filter(Boolean);

  return {
    igdbId: best.id,
    boxArtUrl: coverUrl,
    heroUrl: heroChoices[0]?.url ?? null,
    description,
    developer: pickBestDeveloper(best.involved_companies),
    releaseYear,
    genres,
    screenshots,
    trailerUrl: pickBestTrailer(best.videos),
    igdbRating: pickIgdbRating(best),
    ...igdbPlayModes(best),
    artworkChoices: {
      cover: coverChoices,
      hero: heroChoices,
      banner: heroChoices.slice(0, 4),
    },
    failed: false,
  };
}