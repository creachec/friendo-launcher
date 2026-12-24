import {
  fetchIgdbMetadata,
  fetchSteamGridArtwork,
  fetchSteamGridMetadata,
  type ArtworkChoice,
  type FetchLike,
  type ProviderTimingOptions,
  type ProxyEnv,
} from "./providers.ts";
import { cleanTitle, normalizeTitle, type ArtworkSlot } from "./scoring.ts";

export interface MetadataResponse {
  title: string;
  steamGridDbId: number | null;
  igdbId: number | null;
  boxArtUrl: string | null;
  heroUrl: string | null;
  logoUrl: string | null;
  bannerUrl: string | null;
  iconUrl: string | null;
  description: string | null;
  developer: string | null;
  releaseYear: string | null;
  genres: string[];
  screenshots: string[];
  trailerUrl: string | null;
  igdbRating: number | null;
  playModes: string[];
  maxLocalPlayers: number | null;
  sourcesUsed: string[];
}

export interface ArtworkResponse {
  title: string;
  slot: ArtworkSlot;
  steamGridDbId: number | null;
  igdbId: number | null;
  items: ArtworkChoice[];
}

export interface CacheLike {
  match(request: Request | string): Promise<Response | undefined>;
  put(request: Request | string, response: Response): Promise<void>;
}

export interface ExecutionContextLike {
  waitUntil(promise: Promise<unknown>): void;
}

const VALID_SLOTS = new Set<ArtworkSlot>(["cover", "hero", "logo", "banner", "icon"]);
const SERVICE_VERSION = "1.0.1";
const MAX_TITLE_LEN = 120;
const RATE_WINDOW_MS = 60_000;
const DEFAULT_MAX_TRACKED_IPS = 2_000;

interface RateEntry {
  count: number;
  resetAt: number;
}

/**
 * Best-effort per-isolate fixed-window rate limiter.
 * Cloudflare isolates do not share memory across regions/isolates; this protects
 * each isolate against bursts while preserving active IP limits even at capacity.
 * Provider quotas are additionally protected by edge caching and IGDB outbound pacing.
 */
export function createRateLimiter(maxTrackedIps = DEFAULT_MAX_TRACKED_IPS) {
  const buckets = new Map<string, RateEntry>();
  return function check(ip: string, limitPerMin: number, now: number): { allowed: boolean; retryAfterSec: number } {
    if (limitPerMin <= 0) return { allowed: true, retryAfterSec: 0 };

    const existing = buckets.get(ip);
    if (existing) {
      if (existing.resetAt <= now) {
        buckets.set(ip, { count: 1, resetAt: now + RATE_WINDOW_MS });
        return { allowed: true, retryAfterSec: 0 };
      }
      if (existing.count >= limitPerMin) {
        const retryAfterSec = Math.max(1, Math.ceil((existing.resetAt - now) / 1000));
        return { allowed: false, retryAfterSec };
      }
      existing.count += 1;
      return { allowed: true, retryAfterSec: 0 };
    }

    if (buckets.size >= maxTrackedIps) {
      let soonestReset = Infinity;
      for (const [k, v] of buckets) {
        if (v.resetAt <= now) {
          buckets.delete(k);
        } else if (v.resetAt < soonestReset) {
          soonestReset = v.resetAt;
        }
      }
      // Preserve active rate-limit records instead of clearing the map at capacity;
      // reject unseen IPs until an active window expires.
      if (buckets.size >= maxTrackedIps) {
        const retryAfterSec = Number.isFinite(soonestReset)
          ? Math.max(1, Math.ceil((soonestReset - now) / 1000))
          : 5;
        return { allowed: false, retryAfterSec };
      }
    }

    buckets.set(ip, { count: 1, resetAt: now + RATE_WINDOW_MS });
    return { allowed: true, retryAfterSec: 0 };
  };
}

function jsonResponse(
  body: unknown,
  status = 200,
  extraHeaders: Record<string, string> = {},
): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: {
      "Content-Type": "application/json; charset=utf-8",
      "X-Content-Type-Options": "nosniff",
      "Access-Control-Allow-Origin": "*",
      "Access-Control-Allow-Methods": "GET, OPTIONS",
      ...extraHeaders,
    },
  });
}

function parsePositiveInt(raw: string | null, fallback: number): number {
  if (!raw) return fallback;
  const n = Number.parseInt(raw, 10);
  return Number.isFinite(n) && n > 0 ? n : fallback;
}

function parseSources(raw: string | null): { useSgdb: boolean; useIgdb: boolean } {
  if (!raw || raw.trim().toLowerCase() === "all") {
    return { useSgdb: true, useIgdb: true };
  }
  const parts = raw
    .toLowerCase()
    .split(",")
    .map((s) => s.trim())
    .filter(Boolean);
  return {
    useSgdb: parts.includes("sgdb") || parts.includes("steamgriddb"),
    useIgdb: parts.includes("igdb"),
  };
}

function defaultEdgeCache(): CacheLike | null {
  const c = (globalThis as { caches?: { default?: CacheLike } }).caches?.default;
  return c ?? null;
}

async function storeInEdgeCache(
  edgeCache: CacheLike,
  cacheReq: Request,
  payload: unknown,
  ttlSeconds: number,
  ctx?: ExecutionContextLike,
): Promise<void> {
  const cachedResp = jsonResponse(payload, 200, {
    "Cache-Control": `public, max-age=${ttlSeconds}`,
  });
  const putPromise = edgeCache.put(cacheReq, cachedResp);
  if (ctx) ctx.waitUntil(putPromise);
  else await putPromise;
}

export function createHandler(deps?: {
  fetcher?: FetchLike;
  cache?: CacheLike | null;
  now?: () => number;
  sleep?: (ms: number) => Promise<void>;
  maxTrackedIps?: number;
  igdbMinSpacingMs?: number;
  igdbRetry429Ms?: number;
}) {
  const fetcher: FetchLike = deps?.fetcher ?? ((input, init) => fetch(input, init));
  const checkRate = createRateLimiter(deps?.maxTrackedIps ?? DEFAULT_MAX_TRACKED_IPS);
  const nowFn = deps?.now ?? (() => Date.now());
  const providerOpts: ProviderTimingOptions = {
    now: nowFn,
    sleep: deps?.sleep,
    igdbMinSpacingMs: deps?.igdbMinSpacingMs,
    igdbRetry429Ms: deps?.igdbRetry429Ms,
  };

  return async function handleRequest(
    request: Request,
    env: ProxyEnv,
    ctx?: ExecutionContextLike,
  ): Promise<Response> {
    if (request.method === "OPTIONS") {
      return new Response(null, {
        status: 204,
        headers: {
          "Access-Control-Allow-Origin": "*",
          "Access-Control-Allow-Methods": "GET, OPTIONS",
          "Access-Control-Max-Age": "86400",
        },
      });
    }

    if (request.method !== "GET") {
      return jsonResponse({ error: "Method not allowed" }, 405, {
        Allow: "GET, OPTIONS",
        "Cache-Control": "no-store",
      });
    }

    const url = new URL(request.url);
    const path = url.pathname.replace(/\/+$/, "") || "/";
    const disabled = (env.PROXY_DISABLED ?? "false").toLowerCase() === "true";

    if (path === "/v1/health" || path === "/") {
      return jsonResponse(
        {
          ok: !disabled,
          service: "friendo-metadata-proxy",
          version: SERVICE_VERSION,
          disabled,
          providers: {
            steamgriddb: Boolean(env.STEAMGRIDDB_API_KEY?.trim()),
            igdb: Boolean(env.IGDB_CLIENT_ID?.trim() && env.IGDB_CLIENT_SECRET?.trim()),
          },
        },
        disabled ? 503 : 200,
        { "Cache-Control": "no-store" },
      );
    }

    if (disabled) {
      return jsonResponse({ error: "Proxy temporarily disabled" }, 503, {
        "Cache-Control": "no-store",
      });
    }

    if (path !== "/v1/metadata" && path !== "/v1/artwork") {
      return jsonResponse({ error: "Not found" }, 404, { "Cache-Control": "no-store" });
    }

    const clientIp = request.headers.get("cf-connecting-ip") ?? "local";
    const rateLimit = parsePositiveInt(env.RATE_LIMIT_PER_MIN ?? null, 60);
    const rl = checkRate(clientIp, rateLimit, nowFn());
    if (!rl.allowed) {
      return jsonResponse({ error: "Rate limit exceeded" }, 429, {
        "Retry-After": String(rl.retryAfterSec),
        "Cache-Control": "no-store",
      });
    }

    const rawTitle = (url.searchParams.get("title") ?? "").trim();
    const rawSteamAppId = (url.searchParams.get("steam_appid") ?? "").trim();
    const rawPlatform = (url.searchParams.get("platform") ?? "").trim().slice(0, 32) || null;

    if (rawTitle.length > MAX_TITLE_LEN) {
      return jsonResponse({ error: "Title exceeds maximum length" }, 400, { "Cache-Control": "no-store" });
    }
    const steamAppId = /^\d{1,10}$/.test(rawSteamAppId) ? Number.parseInt(rawSteamAppId, 10) : null;
    const cleanedTitle = cleanTitle(rawTitle);
    const normTitle = normalizeTitle(rawTitle) || cleanedTitle.toLowerCase();

    if (!cleanedTitle && !steamAppId) {
      return jsonResponse({ error: "Missing title or steam_appid" }, 400, { "Cache-Control": "no-store" });
    }

    const edgeCache = deps && "cache" in deps ? deps.cache ?? null : defaultEdgeCache();
    const cacheTtlEmpty = parsePositiveInt(env.CACHE_TTL_EMPTY_SECONDS ?? null, 21_600);

    if (path === "/v1/metadata") {
      const { useSgdb, useIgdb } = parseSources(url.searchParams.get("sources"));
      if (!useSgdb && !useIgdb) {
        return jsonResponse({ error: "No valid sources requested" }, 400, { "Cache-Control": "no-store" });
      }

      const sgdbKey = env.STEAMGRIDDB_API_KEY?.trim() ?? "";
      const igdbId = env.IGDB_CLIENT_ID?.trim() ?? "";
      const igdbSecret = env.IGDB_CLIENT_SECRET?.trim() ?? "";
      const effSgdb = useSgdb && Boolean(sgdbKey);
      const effIgdb = useIgdb && Boolean(igdbId && igdbSecret && cleanedTitle);
      const sourceKey = `${effSgdb ? "s" : ""}${effIgdb ? "i" : ""}` || "none";

      // v2: responses now carry play modes; old cached entries lack them.
      const cacheKeyUrl = new URL("/__cache/v2/metadata", url.origin);
      cacheKeyUrl.searchParams.set("q", normTitle);
      if (steamAppId) cacheKeyUrl.searchParams.set("appid", String(steamAppId));
      if (rawPlatform) cacheKeyUrl.searchParams.set("p", rawPlatform.toLowerCase());
      cacheKeyUrl.searchParams.set("src", sourceKey);
      const cacheReq = new Request(cacheKeyUrl.toString(), { method: "GET" });

      if (edgeCache) {
        const hit = await edgeCache.match(cacheReq);
        if (hit) {
          const cloned = new Response(hit.body, hit);
          // Always send no-store to clients so kill-switch (PROXY_DISABLED) takes effect immediately.
          cloned.headers.set("Cache-Control", "no-store");
          cloned.headers.set("X-Friendo-Cache", "HIT");
          return cloned;
        }
      }

      const [sgdb, igdb] = await Promise.all([
        useSgdb && sgdbKey
          ? fetchSteamGridMetadata(cleanedTitle, steamAppId, sgdbKey, fetcher)
          : Promise.resolve(null),
        useIgdb && igdbId && igdbSecret && cleanedTitle
          ? fetchIgdbMetadata(cleanedTitle, rawPlatform, igdbId, igdbSecret, fetcher, providerOpts)
          : Promise.resolve(null),
      ]);

      const sourcesUsed: string[] = [];
      if (sgdb?.steamGridDbId) sourcesUsed.push("steamgriddb");
      if (igdb?.igdbId) sourcesUsed.push("igdb");

      const anyFailed = Boolean(sgdb?.failed || igdb?.failed);
      if (anyFailed && sourcesUsed.length === 0) {
        return jsonResponse(
          { error: "Upstream metadata provider temporarily unavailable", degraded: true },
          503,
          { "Cache-Control": "no-store", "X-Friendo-Cache": "BYPASS", "X-Friendo-Degraded": "true" },
        );
      }

      const payload: MetadataResponse = {
        title: cleanedTitle || rawTitle,
        steamGridDbId: sgdb?.steamGridDbId ?? null,
        igdbId: igdb?.igdbId ?? null,
        boxArtUrl: sgdb?.boxArtUrl ?? igdb?.boxArtUrl ?? null,
        heroUrl: sgdb?.heroUrl ?? igdb?.heroUrl ?? null,
        logoUrl: sgdb?.logoUrl ?? null,
        bannerUrl: sgdb?.bannerUrl ?? null,
        iconUrl: sgdb?.iconUrl ?? null,
        description: igdb?.description ?? null,
        developer: igdb?.developer ?? null,
        releaseYear: igdb?.releaseYear ?? null,
        genres: igdb?.genres ?? [],
        screenshots: igdb?.screenshots ?? [],
        trailerUrl: igdb?.trailerUrl ?? null,
        igdbRating: igdb?.igdbRating ?? null,
        playModes: igdb?.playModes ?? [],
        maxLocalPlayers: igdb?.maxLocalPlayers ?? null,
        sourcesUsed,
      };

      const hasData = sourcesUsed.length > 0;
      const ttl = hasData
        ? parsePositiveInt(env.CACHE_TTL_METADATA_SECONDS ?? null, 604_800)
        : cacheTtlEmpty;

      const extraHeaders: Record<string, string> = {
        "Cache-Control": "no-store",
        "X-Friendo-Cache": anyFailed ? "BYPASS" : "MISS",
      };
      if (anyFailed) extraHeaders["X-Friendo-Degraded"] = "true";

      if (edgeCache && !anyFailed) {
        await storeInEdgeCache(edgeCache, cacheReq, payload, ttl, ctx);
      }
      return jsonResponse(payload, 200, extraHeaders);
    }

    const slotParam = (url.searchParams.get("slot") ?? "").trim().toLowerCase() as ArtworkSlot;
    if (!VALID_SLOTS.has(slotParam)) {
      return jsonResponse({ error: "Invalid slot (expected cover, hero, logo, banner, icon)" }, 400, {
        "Cache-Control": "no-store",
      });
    }
    const limit = Math.max(1, Math.min(24, parsePositiveInt(url.searchParams.get("limit"), 12)));

    const sgdbKey = env.STEAMGRIDDB_API_KEY?.trim() ?? "";
    const igdbId = env.IGDB_CLIENT_ID?.trim() ?? "";
    const igdbSecret = env.IGDB_CLIENT_SECRET?.trim() ?? "";
    const wantsIgdb = slotParam === "cover" || slotParam === "hero" || slotParam === "banner";
    const effArtSgdb = Boolean(sgdbKey);
    const effArtIgdb = wantsIgdb && Boolean(igdbId && igdbSecret && cleanedTitle);
    const artProvKey = `${effArtSgdb ? "s" : ""}${effArtIgdb ? "i" : ""}` || "none";

    const cacheKeyUrl = new URL("/__cache/v1/artwork", url.origin);
    cacheKeyUrl.searchParams.set("q", normTitle);
    cacheKeyUrl.searchParams.set("slot", slotParam);
    cacheKeyUrl.searchParams.set("limit", String(limit));
    if (steamAppId) cacheKeyUrl.searchParams.set("appid", String(steamAppId));
    if (rawPlatform) cacheKeyUrl.searchParams.set("p", rawPlatform.toLowerCase());
    cacheKeyUrl.searchParams.set("prov", artProvKey);
    const cacheReq = new Request(cacheKeyUrl.toString(), { method: "GET" });

    if (edgeCache) {
      const hit = await edgeCache.match(cacheReq);
      if (hit) {
        const cloned = new Response(hit.body, hit);
        cloned.headers.set("Cache-Control", "no-store");
        cloned.headers.set("X-Friendo-Cache", "HIT");
        return cloned;
      }
    }

    const [sgdbArt, igdbMeta] = await Promise.all([
      sgdbKey
        ? fetchSteamGridArtwork(cleanedTitle, slotParam, steamAppId, limit, sgdbKey, fetcher)
        : Promise.resolve({ steamGridDbId: null, items: [] as ArtworkChoice[], failed: false }),
      wantsIgdb && igdbId && igdbSecret && cleanedTitle
        ? fetchIgdbMetadata(cleanedTitle, rawPlatform, igdbId, igdbSecret, fetcher, providerOpts)
        : Promise.resolve(null),
    ]);

    const igdbBonus = igdbMeta && wantsIgdb ? igdbMeta.artworkChoices[slotParam].slice(0, 2) : [];
    const sgdbCap = Math.max(1, limit - igdbBonus.length);
    const items: ArtworkChoice[] = sgdbArt.items.slice(0, sgdbCap);
    const seen = new Set(items.map((i) => i.url));
    for (const choice of igdbBonus) {
      if (!seen.has(choice.url) && items.length < limit) {
        seen.add(choice.url);
        items.push(choice);
      }
    }
    for (const extra of sgdbArt.items.slice(sgdbCap)) {
      if (!seen.has(extra.url) && items.length < limit) {
        seen.add(extra.url);
        items.push(extra);
      }
    }

    const anyFailed = Boolean(sgdbArt.failed || igdbMeta?.failed);
    if (anyFailed && items.length === 0) {
      return jsonResponse(
        { error: "Upstream artwork provider temporarily unavailable", degraded: true },
        503,
        { "Cache-Control": "no-store", "X-Friendo-Cache": "BYPASS", "X-Friendo-Degraded": "true" },
      );
    }

    const payload: ArtworkResponse = {
      title: cleanedTitle || rawTitle,
      slot: slotParam,
      steamGridDbId: sgdbArt.steamGridDbId,
      igdbId: igdbMeta?.igdbId ?? null,
      items,
    };

    const ttl = items.length > 0
      ? parsePositiveInt(env.CACHE_TTL_ARTWORK_SECONDS ?? null, 259_200)
      : cacheTtlEmpty;

    const extraHeaders: Record<string, string> = {
      "Cache-Control": "no-store",
      "X-Friendo-Cache": anyFailed ? "BYPASS" : "MISS",
    };
    if (anyFailed) extraHeaders["X-Friendo-Degraded"] = "true";

    if (edgeCache && !anyFailed) {
      await storeInEdgeCache(edgeCache, cacheReq, payload, ttl, ctx);
    }
    return jsonResponse(payload, 200, extraHeaders);
  };
}

const defaultHandler = createHandler();

export default {
  fetch(request: Request, env: ProxyEnv, ctx: ExecutionContextLike): Promise<Response> {
    return defaultHandler(request, env, ctx);
  },
};