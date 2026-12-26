import assert from "node:assert/strict";
import test from "node:test";
import {
  createHandler,
  createRateLimiter,
  type ArtworkResponse,
  type CacheLike,
  type MetadataResponse,
} from "./index.ts";
import { resetProviderCachesForTests, type FetchLike, type ProxyEnv } from "./providers.ts";
import {
  cleanTitle,
  escapeApicalypseSearch,
  isAllowedMediaUrl,
  normalizeTitle,
  pickBestDeveloper,
  pickBestIgdbGame,
  pickBestSteamGridGame,
  pickBestTrailer,
  igdbPlayModes,
} from "./scoring.ts";

function jsonRes(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

function makeMemoryCache(): CacheLike & { stored: Map<string, Response> } {
  const map = new Map<string, Response>();
  return {
    stored: map,
    async match(req) {
      const key = typeof req === "string" ? req : req.url;
      const hit = map.get(key);
      return hit ? hit.clone() : undefined;
    },
    async put(req, res) {
      const key = typeof req === "string" ? req : req.url;
      map.set(key, res.clone());
    },
  };
}

test("cleanTitle removes ROM tags and preserves edition names", () => {
  assert.equal(cleanTitle("Chrono Trigger (USA) [!].sfc"), "Chrono Trigger");
  assert.equal(cleanTitle("The_Legend_of_Zelda™ (Europe) (En,Fr,De) (Rev 1).z64"), "The Legend of Zelda");
  assert.equal(cleanTitle("Control (Ultimate Edition)"), "Control (Ultimate Edition)");
  assert.equal(cleanTitle("Resident Evil (Revelations)"), "Resident Evil (Revelations)");
  assert.equal(cleanTitle("Super Mario World (USA) (Rev A).sfc"), "Super Mario World");
  assert.equal(cleanTitle("Elden Ring (Shadow of the Erdtree Edition)"), "Elden Ring (Shadow of the Erdtree Edition)");
  assert.equal(cleanTitle("Final Fantasy VII (USA) (Disc 1).chd"), "Final Fantasy VII");
  assert.equal(cleanTitle("MONOPOLY v1.0"), "MONOPOLY");
  assert.equal(cleanTitle("Grand Theft Auto V"), "Grand Theft Auto V");
  assert.equal(cleanTitle("Danganronpa V3"), "Danganronpa V3");
  assert.equal(cleanTitle("Custom Robo V2"), "Custom Robo V2");
});

test("normalizeTitle preserves non-Latin Unicode characters and prevents cache collisions", () => {
  assert.equal(normalizeTitle("星のカービィ"), "星のカービィ");
  assert.equal(normalizeTitle("ゼルダの伝説"), "ゼルダの伝説");
  assert.notEqual(normalizeTitle("星のカービィ"), normalizeTitle("ゼルダの伝説"));
  assert.equal(normalizeTitle("Pokémon: Emerald"), "pokemon emerald");
});

test("non-Latin exact titles win in both SteamGridDB and IGDB pickers", () => {
  const sgdb = pickBestSteamGridGame(
    [
      { id: 1, name: "星のカービィ スーパーデラックス", verified: true },
      { id: 2, name: "星のカービィ", verified: true },
    ],
    "星のカービィ",
  );
  assert.equal(sgdb?.id, 2);

  const igdb = pickBestIgdbGame(
    [
      { id: 10, name: "ゼルダの伝説 時のオカリナ", game_type: { type: "Main Game" } },
      { id: 20, name: "星のカービィ", game_type: { type: "Main Game" } },
    ],
    "星のカービィ",
  );
  assert.equal(igdb?.id, 20);
});

test("escapeApicalypseSearch strips injection characters", () => {
  assert.equal(escapeApicalypseSearch('Halo"; where id > 0;\n'), "Halo where id > 0");
});

test("isAllowedMediaUrl enforces HTTPS and allowlisted CDN hosts", () => {
  assert.equal(isAllowedMediaUrl("https://cdn2.steamgriddb.com/grid/abc.png"), true);
  assert.equal(isAllowedMediaUrl("https://images.igdb.com/igdb/image/upload/t_cover_big_2x/co1234.jpg"), true);
  assert.equal(isAllowedMediaUrl("http://cdn2.steamgriddb.com/grid/abc.png"), false);
  assert.equal(isAllowedMediaUrl("https://evil.example/grid.png"), false);
});

test("pickBestIgdbGame prefers main game + exact platform match and rejects prototype keys", () => {
  const picked = pickBestIgdbGame(
    [
      {
        id: 1,
        name: "Hollow Knight: Godmaster",
        game_type: { type: "DLC" },
        platforms: [{ name: "PC (Microsoft Windows)", abbreviation: "PC" }],
        total_rating_count: 200,
      },
      {
        id: 2,
        name: "Hollow Knight",
        game_type: { type: "Main Game" },
        platforms: [{ name: "PC (Microsoft Windows)", abbreviation: "PC" }],
        cover: { image_id: "co1rgi" },
        summary: "Forge your own path in Hollow Knight!",
        total_rating_count: 1500,
      },
    ],
    "Hollow Knight",
    "steam",
  );
  assert.equal(picked?.id, 2);

  // Game Boy (gb) must not grant platform boost to Game Boy Advance.
  const gbPicked = pickBestIgdbGame(
    [
      {
        id: 100,
        name: "Metroid II",
        game_type: { type: "Main Game" },
        platforms: [{ name: "Game Boy Advance", abbreviation: "GBA" }],
      },
      {
        id: 101,
        name: "Metroid II",
        game_type: { type: "Main Game" },
        platforms: [{ name: "Game Boy", abbreviation: "GB" }],
      },
    ],
    "Metroid II",
    "gb",
  );
  assert.equal(gbPicked?.id, 101);

  // Prototype property names as platform must not throw.
  const protoSafe = pickBestIgdbGame(
    [
      {
        id: 200,
        name: "Doom",
        game_type: { type: "Main Game" },
        platforms: [{ name: "PC (Microsoft Windows)", abbreviation: "PC" }],
      },
    ],
    "Doom",
    "constructor",
  );
  assert.equal(protoSafe?.id, 200);

  // Exact title match (compatible type & platform) must beat a richly populated sequel.
  const portalPicked = pickBestIgdbGame(
    [
      {
        id: 1,
        name: "Portal",
        game_type: { type: "Main Game" },
        platforms: [{ name: "PC (Microsoft Windows)", abbreviation: "PC" }],
      },
      {
        id: 2,
        name: "Portal 2",
        game_type: { type: "Main Game" },
        platforms: [{ name: "PC (Microsoft Windows)", abbreviation: "PC" }],
        cover: { image_id: "co1rs4" },
        summary: "Sequel to Portal.",
        total_rating_count: 2500,
      },
    ],
    "Portal",
    "pc",
  );
  assert.equal(portalPicked?.id, 1);
});

test("pickBestSteamGridGame avoids soundtrack when searching main title", () => {
  const picked = pickBestSteamGridGame(
    [
      { id: 10, name: "Hades Official Soundtrack", verified: true },
      { id: 20, name: "Hades", verified: true },
    ],
    "Hades",
  );
  assert.equal(picked?.id, 20);
});

test("pickBestDeveloper prioritizes developer:true over publisher", () => {
  const dev = pickBestDeveloper([
    { publisher: true, developer: false, company: { name: "Publisher Inc" } },
    { publisher: false, developer: true, company: { name: "Team Cherry" } },
  ]);
  assert.equal(dev, "Team Cherry");
});

test("pickBestTrailer selects official launch trailer and validates YouTube ID", () => {
  const url = pickBestTrailer([
    { name: "Dev Diary #1", video_id: "aaaaaaaaaaa" },
    { name: "Launch Trailer", video_id: "UAO2urG23S4" },
    { name: "Bad", video_id: "https://evil.com" },
  ]);
  assert.equal(url, "https://www.youtube.com/watch?v=UAO2urG23S4");
});

test("GET /v1/health reports configured providers without exposing keys", async () => {
  const handler = createHandler({ cache: null });
  const res = await handler(new Request("https://proxy.test/v1/health"), {
    STEAMGRIDDB_API_KEY: "super-secret-sgdb",
    IGDB_CLIENT_ID: "id-123",
    IGDB_CLIENT_SECRET: "super-secret-igdb",
  });
  assert.equal(res.status, 200);
  const text = await res.text();
  assert.equal(text.includes("super-secret"), false);
  const body = JSON.parse(text);
  assert.equal(body.ok, true);
  assert.deepEqual(body.providers, { steamgriddb: true, igdb: true, googleDriveOAuth: false });
});

test("GET /v1/metadata merges SteamGridDB + IGDB, caches internally with no-store externally, and counts all SGDB calls", async () => {
  resetProviderCachesForTests();
  let sgdbHostCalls = 0;
  let igdbCalls = 0;
  let tokenCalls = 0;

  const mockFetch: FetchLike = async (input) => {
    const url = String(input);
    if (url.startsWith("https://www.steamgriddb.com/")) {
      sgdbHostCalls++;
    }
    if (url.includes("/games/steam/367520")) {
      return jsonRes({ data: { id: 5255 } });
    }
    if (url.includes("/grids/game/5255?dimensions=600x900")) {
      return jsonRes({
        data: [{ id: 1, url: "https://cdn2.steamgriddb.com/grid/hk-cover.png", thumb: "https://cdn2.steamgriddb.com/thumb/hk-cover.jpg", width: 600, height: 900, mime: "image/png", score: 15 }],
      });
    }
    if (url.includes("/grids/game/5255?dimensions=460x215")) {
      return jsonRes({
        data: [{ id: 2, url: "https://cdn2.steamgriddb.com/grid/hk-banner.png", width: 920, height: 430, mime: "image/png", score: 12 }],
      });
    }
    if (url.includes("/heroes/game/5255")) {
      return jsonRes({
        data: [{ id: 3, url: "https://cdn2.steamgriddb.com/hero/hk-hero.jpg", width: 1920, height: 620, mime: "image/jpeg", score: 10 }],
      });
    }
    if (url.includes("/logos/game/5255")) {
      return jsonRes({
        data: [{ id: 4, url: "https://cdn2.steamgriddb.com/logo/hk-logo.png", width: 800, height: 300, mime: "image/png", score: 8 }],
      });
    }
    if (url.includes("/icons/game/5255")) {
      return jsonRes({
        data: [{ id: 5, url: "https://cdn2.steamgriddb.com/icon/hk-icon.png", width: 256, height: 256, mime: "image/png", score: 5 }],
      });
    }
    if (url.startsWith("https://id.twitch.tv/oauth2/token")) {
      tokenCalls++;
      return jsonRes({ access_token: "twitch-tok-abc", expires_in: 3600 });
    }
    if (url === "https://api.igdb.com/v4/games") {
      igdbCalls++;
      return jsonRes([
        {
          id: 14593,
          name: "Hollow Knight",
          summary: "Forge your own path in Hollow Knight!",
          game_type: { type: "Main Game" },
          total_rating: 90.4,
          total_rating_count: 1800,
          first_release_date: 1487894400,
          cover: { image_id: "co1rgi" },
          artworks: [{ image_id: "ar1234", width: 1920, height: 1080 }],
          screenshots: [{ image_id: "sc111" }, { image_id: "sc222" }],
          genres: [{ name: "Adventure" }, { name: "Indie" }],
          involved_companies: [{ developer: true, company: { name: "Team Cherry" } }],
          platforms: [{ name: "PC (Microsoft Windows)", abbreviation: "PC" }],
          videos: [{ name: "Launch Trailer", video_id: "UAO2urG23S4" }],
        },
      ]);
    }
    return new Response("not found", { status: 404 });
  };

  const cache = makeMemoryCache();
  const handler = createHandler({ fetcher: mockFetch, cache, igdbMinSpacingMs: 0 });
  const env: ProxyEnv = {
    STEAMGRIDDB_API_KEY: "sgdb-k",
    IGDB_CLIENT_ID: "igdb-id",
    IGDB_CLIENT_SECRET: "igdb-sec",
  };

  const req1 = new Request("https://proxy.test/v1/metadata?title=Hollow+Knight&steam_appid=367520&platform=steam");
  const res1 = await handler(req1, env);
  assert.equal(res1.status, 200);
  assert.equal(res1.headers.get("X-Friendo-Cache"), "MISS");
  assert.equal(res1.headers.get("Cache-Control"), "no-store");
  const body1 = (await res1.json()) as MetadataResponse;
  assert.equal(body1.steamGridDbId, 5255);
  assert.equal(body1.igdbId, 14593);
  assert.equal(body1.boxArtUrl, "https://cdn2.steamgriddb.com/grid/hk-cover.png");
  assert.equal(body1.bannerUrl, "https://cdn2.steamgriddb.com/grid/hk-banner.png");
  assert.equal(body1.heroUrl, "https://cdn2.steamgriddb.com/hero/hk-hero.jpg");
  assert.equal(body1.logoUrl, "https://cdn2.steamgriddb.com/logo/hk-logo.png");
  assert.equal(body1.iconUrl, "https://cdn2.steamgriddb.com/icon/hk-icon.png");
  assert.equal(body1.developer, "Team Cherry");
  assert.equal(body1.releaseYear, "2017");
  assert.equal(body1.igdbRating, 90);
  assert.equal(body1.trailerUrl, "https://www.youtube.com/watch?v=UAO2urG23S4");
  assert.deepEqual(body1.screenshots, [
    "https://images.igdb.com/igdb/image/upload/t_1080p/sc111.jpg",
    "https://images.igdb.com/igdb/image/upload/t_1080p/sc222.jpg",
  ]);
  assert.deepEqual(body1.sourcesUsed, ["steamgriddb", "igdb"]);

  // Edge cache entry uses Worker's own origin and carries internal max-age TTL.
  const storedEntries = [...cache.stored.entries()];
  assert.equal(storedEntries.length, 1);
  assert.ok(storedEntries[0][0].startsWith("https://proxy.test/__cache/v2/metadata?"));
  assert.equal(storedEntries[0][1].headers.get("Cache-Control"), "public, max-age=604800");

  const sgdbCallsAfterFirst = sgdbHostCalls;
  const res2 = await handler(req1, env);
  assert.equal(res2.status, 200);
  assert.equal(res2.headers.get("X-Friendo-Cache"), "HIT");
  assert.equal(res2.headers.get("Cache-Control"), "no-store");
  assert.equal(sgdbHostCalls, sgdbCallsAfterFirst);
  assert.equal(igdbCalls, 1);
  assert.equal(tokenCalls, 1);

  // sources=igdb must make ZERO requests to steamgriddb.com (not even autocomplete).
  const res3 = await handler(
    new Request("https://proxy.test/v1/metadata?title=Hollow+Knight&sources=igdb"),
    env,
  );
  assert.equal(res3.status, 200);
  const body3 = (await res3.json()) as MetadataResponse;
  assert.deepEqual(body3.sourcesUsed, ["igdb"]);
  assert.equal(sgdbHostCalls, sgdbCallsAfterFirst);
  assert.equal(tokenCalls, 1);
});

test("GET /v1/metadata preserves pre-1970 IGDB release dates and isolates non-Latin cache keys", async () => {
  resetProviderCachesForTests();
  const mockFetch: FetchLike = async (input, init) => {
    const url = String(input);
    if (url.startsWith("https://id.twitch.tv/oauth2/token")) {
      return jsonRes({ access_token: "tok", expires_in: 3600 });
    }
    if (url === "https://api.igdb.com/v4/games") {
      const body = String(init?.body ?? "");
      if (body.includes("Spacewar")) {
        return jsonRes([{ id: 1962, name: "Spacewar!", first_release_date: -252460800, game_type: { type: "Main Game" } }]);
      }
      if (body.includes("ゼルダの伝説")) {
        return jsonRes([{ id: 7001, name: "ゼルダの伝説", game_type: { type: "Main Game" } }]);
      }
      if (body.includes("星のカービィ")) {
        return jsonRes([{ id: 7002, name: "星のカービィ", game_type: { type: "Main Game" } }]);
      }
      return jsonRes([]);
    }
    return new Response("not found", { status: 404 });
  };

  const cache = makeMemoryCache();
  const handler = createHandler({ fetcher: mockFetch, cache, igdbMinSpacingMs: 0 });
  const env: ProxyEnv = { IGDB_CLIENT_ID: "id", IGDB_CLIENT_SECRET: "sec" };

  const spacewar = (await (await handler(new Request("https://proxy.test/v1/metadata?title=Spacewar!&sources=igdb"), env)).json()) as MetadataResponse;
  assert.equal(spacewar.releaseYear, "1962");

  const zelda = (await (await handler(new Request("https://proxy.test/v1/metadata?title=%E3%82%BC%E3%83%AB%E3%83%80%E3%81%AE%E4%BC%9D%E8%AA%AC&sources=igdb"), env)).json()) as MetadataResponse;
  const kirby = (await (await handler(new Request("https://proxy.test/v1/metadata?title=%E6%98%9F%E3%81%AE%E3%82%AB%E3%83%BC%E3%83%93%E3%82%A3&sources=igdb"), env)).json()) as MetadataResponse;
  assert.equal(zelda.igdbId, 7001);
  assert.equal(kirby.igdbId, 7002);
});

test("upstream 503 failures never poison edge cache and recover cleanly on retry", async () => {
  resetProviderCachesForTests();
  let igdbDown = true;
  let sgdbDown = false;

  const mockFetch: FetchLike = async (input) => {
    const url = String(input);
    if (url.startsWith("https://www.steamgriddb.com/")) {
      if (sgdbDown) return new Response("unavailable", { status: 503 });
      if (url.includes("/search/autocomplete/")) return jsonRes({ data: [{ id: 88, name: "Hades" }] });
      if (url.includes("/grids/game/88?dimensions=600x900")) {
        return jsonRes({ data: [{ id: 1, url: "https://cdn2.steamgriddb.com/grid/hades.png", width: 600, height: 900, mime: "image/png" }] });
      }
      return jsonRes({ data: [] });
    }
    if (url.startsWith("https://id.twitch.tv/oauth2/token")) {
      return jsonRes({ access_token: "tok", expires_in: 3600 });
    }
    if (url === "https://api.igdb.com/v4/games") {
      if (igdbDown) return new Response("service unavailable", { status: 503 });
      return jsonRes([{ id: 900, name: "Hades", summary: "Defy the god of the dead.", total_rating: 93, game_type: { type: "Main Game" } }]);
    }
    return new Response("not found", { status: 404 });
  };

  const cache = makeMemoryCache();
  const handler = createHandler({ fetcher: mockFetch, cache, igdbMinSpacingMs: 0 });
  const env: ProxyEnv = { STEAMGRIDDB_API_KEY: "k", IGDB_CLIENT_ID: "id", IGDB_CLIENT_SECRET: "sec" };

  // Partial failure (IGDB 503, SGDB OK): returns useful SGDB data, marks degraded, does NOT cache.
  const partialRes = await handler(new Request("https://proxy.test/v1/metadata?title=Hades"), env);
  assert.equal(partialRes.status, 200);
  assert.equal(partialRes.headers.get("X-Friendo-Degraded"), "true");
  assert.equal(partialRes.headers.get("X-Friendo-Cache"), "BYPASS");
  assert.equal(cache.stored.size, 0);
  const partialBody = (await partialRes.json()) as MetadataResponse;
  assert.equal(partialBody.boxArtUrl, "https://cdn2.steamgriddb.com/grid/hades.png");
  assert.equal(partialBody.igdbId, null);

  // Total failure (both 503): returns 503 and does NOT cache.
  sgdbDown = true;
  const totalFailRes = await handler(new Request("https://proxy.test/v1/metadata?title=Hades"), env);
  assert.equal(totalFailRes.status, 503);
  assert.equal(cache.stored.size, 0);

  // Exact SteamGridDB lookup fails (503) and autocomplete returns empty -> must preserve failure (503, uncached).
  const steamFallbackFailHandler = createHandler({
    fetcher: async (input) => {
      const url = String(input);
      if (url.includes("/games/steam/400")) return new Response("down", { status: 503 });
      if (url.includes("/search/autocomplete/")) return jsonRes({ data: [] });
      return new Response("not found", { status: 404 });
    },
    cache: makeMemoryCache(),
    igdbMinSpacingMs: 0,
  });
  const steamFailRes = await steamFallbackFailHandler(
    new Request("https://proxy.test/v1/metadata?title=Portal&steam_appid=400&sources=sgdb"),
    { STEAMGRIDDB_API_KEY: "k" },
  );
  assert.equal(steamFailRes.status, 503);

  // Cache key isolates configured providers: adding IGDB secrets later must not hit an SGDB-only cached entry.
  const provCache = makeMemoryCache();
  let igdbCalledAfterConfig = 0;
  const provHandler = createHandler({
    fetcher: async (input) => {
      const url = String(input);
      if (url.includes("/search/autocomplete/")) return jsonRes({ data: [{ id: 77, name: "Limbo" }] });
      if (url.includes("/grids/game/77?dimensions=600x900")) {
        return jsonRes({ data: [{ id: 1, url: "https://cdn2.steamgriddb.com/grid/limbo.png", width: 600, height: 900, mime: "image/png" }] });
      }
      if (url.startsWith("https://www.steamgriddb.com/")) return jsonRes({ data: [] });
      if (url.startsWith("https://id.twitch.tv/oauth2/token")) return jsonRes({ access_token: "tok", expires_in: 3600 });
      if (url === "https://api.igdb.com/v4/games") {
        igdbCalledAfterConfig++;
        return jsonRes([{ id: 777, name: "Limbo", summary: "Dark puzzle platformer.", game_type: { type: "Main Game" } }]);
      }
      return new Response("not found", { status: 404 });
    },
    cache: provCache,
    igdbMinSpacingMs: 0,
  });
  const reqLimbo = new Request("https://proxy.test/v1/metadata?title=Limbo&sources=all");
  const rSgdbOnly = await provHandler(reqLimbo, { STEAMGRIDDB_API_KEY: "k" });
  assert.equal(rSgdbOnly.status, 200);
  const rBothConfigured = await provHandler(reqLimbo, { STEAMGRIDDB_API_KEY: "k", IGDB_CLIENT_ID: "id", IGDB_CLIENT_SECRET: "sec" });
  assert.equal(rBothConfigured.status, 200);
  assert.equal(rBothConfigured.headers.get("X-Friendo-Cache"), "MISS");
  assert.equal(igdbCalledAfterConfig, 1);

  // Recovery: both providers healthy -> returns full merged payload and caches it.
  sgdbDown = false;
  igdbDown = false;
  const recoveredRes = await handler(new Request("https://proxy.test/v1/metadata?title=Hades"), env);
  assert.equal(recoveredRes.status, 200);
  assert.equal(recoveredRes.headers.get("X-Friendo-Cache"), "MISS");
  assert.equal(recoveredRes.headers.get("X-Friendo-Degraded"), null);
  assert.equal(cache.stored.size, 1);
  const recoveredBody = (await recoveredRes.json()) as MetadataResponse;
  assert.equal(recoveredBody.igdbId, 900);
  assert.equal(recoveredBody.igdbRating, 93);
});

test("IGDB pacing spaces concurrent requests and retries once on HTTP 429", async () => {
  resetProviderCachesForTests();
  let fakeNow = 10_000;
  const sleeps: number[] = [];
  let igdbAttempts = 0;

  const mockFetch: FetchLike = async (input) => {
    const url = String(input);
    if (url.startsWith("https://id.twitch.tv/oauth2/token")) {
      return jsonRes({ access_token: "tok", expires_in: 3600 });
    }
    if (url === "https://api.igdb.com/v4/games") {
      igdbAttempts++;
      if (igdbAttempts === 1) return new Response("too many requests", { status: 429 });
      return jsonRes([{ id: 321, name: "Portal", game_type: { type: "Main Game" } }]);
    }
    return new Response("not found", { status: 404 });
  };

  const handler = createHandler({
    fetcher: mockFetch,
    cache: null,
    now: () => fakeNow,
    sleep: async (ms) => {
      sleeps.push(ms);
      fakeNow += ms;
    },
    igdbMinSpacingMs: 260,
    igdbRetry429Ms: 350,
  });
  const env: ProxyEnv = { IGDB_CLIENT_ID: "id", IGDB_CLIENT_SECRET: "sec" };

  const res = await handler(new Request("https://proxy.test/v1/metadata?title=Portal&sources=igdb"), env);
  assert.equal(res.status, 200);
  const body = (await res.json()) as MetadataResponse;
  assert.equal(body.igdbId, 321);
  assert.equal(igdbAttempts, 2);
  assert.ok(sleeps.includes(350));
});

test("GET /v1/artwork returns combined SteamGridDB + IGDB selectable choices", async () => {
  resetProviderCachesForTests();
  const mockFetch: FetchLike = async (input) => {
    const url = String(input);
    if (url.includes("/search/autocomplete/")) {
      return jsonRes({ data: [{ id: 99, name: "Celeste" }] });
    }
    if (url.includes("/grids/game/99?dimensions=600x900")) {
      return jsonRes({
        data: [
          { id: 101, url: "https://cdn2.steamgriddb.com/grid/c1.png", thumb: "https://cdn2.steamgriddb.com/thumb/c1.jpg", width: 600, height: 900, mime: "image/png", score: 20, style: "alternate", author: { name: "alice" } },
          { id: 102, url: "https://cdn2.steamgriddb.com/grid/c2.png", thumb: "https://cdn2.steamgriddb.com/thumb/c2.jpg", width: 600, height: 900, mime: "image/png", score: 10, nsfw: true },
        ],
      });
    }
    if (url.startsWith("https://id.twitch.tv/oauth2/token")) {
      return jsonRes({ access_token: "tok", expires_in: 3600 });
    }
    if (url === "https://api.igdb.com/v4/games") {
      return jsonRes([
        { id: 500, name: "Celeste", game_type: { type: "Main Game" }, cover: { image_id: "co3byy" } },
      ]);
    }
    return new Response("not found", { status: 404 });
  };

  const handler = createHandler({ fetcher: mockFetch, cache: makeMemoryCache(), igdbMinSpacingMs: 0 });
  const res = await handler(
    new Request("https://proxy.test/v1/artwork?title=Celeste&slot=cover&limit=8"),
    { STEAMGRIDDB_API_KEY: "k", IGDB_CLIENT_ID: "id", IGDB_CLIENT_SECRET: "sec" },
  );
  assert.equal(res.status, 200);
  assert.equal(res.headers.get("Cache-Control"), "no-store");
  const body = (await res.json()) as ArtworkResponse;
  assert.equal(body.slot, "cover");
  assert.equal(body.items.length, 2);
  assert.equal(body.items[0].source, "steamgriddb");
  assert.equal(body.items[0].author, "alice");
  assert.equal(body.items[1].source, "igdb");
});

test("rate limiting preserves active limits at capacity, and kill-switch + validation reject bad traffic", async () => {
  const check = createRateLimiter(2);
  const t0 = 1_700_000_000_000;
  assert.equal(check("10.0.0.1", 1, t0).allowed, true);
  assert.equal(check("10.0.0.1", 1, t0 + 100).allowed, false);
  assert.equal(check("10.0.0.2", 1, t0 + 200).allowed, true);
  // Map is now at capacity (2): unseen IP is rejected rather than clearing active buckets,
  // and previously rate-limited 10.0.0.1 stays blocked.
  assert.equal(check("10.0.0.3", 1, t0 + 300).allowed, false);
  assert.equal(check("10.0.0.1", 1, t0 + 400).allowed, false);

  const handler = createHandler({ cache: null, now: () => t0 });
  const env: ProxyEnv = { RATE_LIMIT_PER_MIN: "2" };

  const postRes = await handler(new Request("https://proxy.test/v1/metadata?title=Halo", { method: "POST" }), env);
  assert.equal(postRes.status, 405);

  const badRes = await handler(new Request("https://proxy.test/v1/metadata"), env);
  assert.equal(badRes.status, 400);

  const badSlot = await handler(new Request("https://proxy.test/v1/artwork?title=Halo&slot=invalid"), env);
  assert.equal(badSlot.status, 400);

  const rlRes = await handler(
    new Request("https://proxy.test/v1/metadata?title=Halo", { headers: { "cf-connecting-ip": "1.2.3.4" } }),
    { RATE_LIMIT_PER_MIN: "1" },
  );
  assert.equal(rlRes.status, 200);
  const rlRes2 = await handler(
    new Request("https://proxy.test/v1/metadata?title=Halo", { headers: { "cf-connecting-ip": "1.2.3.4" } }),
    { RATE_LIMIT_PER_MIN: "1" },
  );
  assert.equal(rlRes2.status, 429);
  assert.ok(Number(rlRes2.headers.get("Retry-After")) >= 1);

  const disabledRes = await handler(
    new Request("https://proxy.test/v1/metadata?title=Halo"),
    { PROXY_DISABLED: "true" },
  );
  assert.equal(disabledRes.status, 503);
});
test("igdbPlayModes maps IGDB modes to the launcher's play-mode tags", () => {
  const out = igdbPlayModes({
    id: 1,
    game_modes: [{ name: "Single player" }, { name: "Co-operative" }, { name: "Split screen" }],
    multiplayer_modes: [{ offlinecoop: true, offlinecoopmax: 4, onlinecoop: true, splitscreen: true }, { offlinemax: 2 }],
  });
  assert.deepEqual(out.playModes, ["single", "coop", "coop_local", "coop_online", "shared_screen", "pvp_local"]);
  assert.equal(out.maxLocalPlayers, 4);
  assert.deepEqual(igdbPlayModes({ id: 2 }), { playModes: [], maxLocalPlayers: null });
});

test("Google Drive OAuth broker config, exchange, refresh and validation", async () => {
  const calls: Array<{ url: string; body: string }> = [];
  const fakeFetch: FetchLike = async (input, init) => {
    const url = typeof input === "string" ? input : input instanceof URL ? input.toString() : input.url;
    const body = typeof init?.body === "string" ? init.body : "";
    calls.push({ url, body });
    if (body.includes("grant_type=authorization_code")) {
      return new Response(
        JSON.stringify({
          access_token: "ya29.test-access",
          refresh_token: "1//test-refresh",
          expires_in: 3600,
          scope: "https://www.googleapis.com/auth/drive.file",
          token_type: "Bearer",
        }),
        { status: 200, headers: { "Content-Type": "application/json" } },
      );
    }
    if (body.includes("refresh_token=expired-tok")) {
      return new Response(JSON.stringify({ error: "invalid_grant" }), {
        status: 400,
        headers: { "Content-Type": "application/json" },
      });
    }
    return new Response(
      JSON.stringify({ access_token: "ya29.refreshed", expires_in: 3500 }),
      { status: 200, headers: { "Content-Type": "application/json" } },
    );
  };

  const handler = createHandler({ fetcher: fakeFetch, cache: null });

  // Unconfigured proxy reports enabled: false without leaking secrets
  const offCfg = await handler(new Request("https://proxy.test/v1/oauth/google-drive/config"), {});
  assert.equal(offCfg.status, 200);
  assert.deepEqual(await offCfg.json(), { enabled: false, clientId: null });

  const env: ProxyEnv = {
    GOOGLE_DRIVE_CLIENT_ID: "test-client-id.apps.googleusercontent.com",
    GOOGLE_DRIVE_CLIENT_SECRET: "super-secret-value",
  };

  const onCfg = await handler(new Request("https://proxy.test/v1/oauth/google-drive/config"), env);
  assert.equal(onCfg.status, 200);
  const cfgBody = (await onCfg.json()) as Record<string, unknown>;
  assert.deepEqual(cfgBody, { enabled: true, clientId: "test-client-id.apps.googleusercontent.com" });
  assert.equal(JSON.stringify(cfgBody).includes("super-secret-value"), false);

  // Rejects non-loopback redirectUri
  const badRedirect = await handler(
    new Request("https://proxy.test/v1/oauth/google-drive/exchange", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        code: "auth-code",
        codeVerifier: "a".repeat(48),
        redirectUri: "https://evil.example/cb",
      }),
    }),
    env,
  );
  assert.equal(badRedirect.status, 400);

  // Exchanges valid PKCE auth code using Cloudflare secrets
  const okEx = await handler(
    new Request("https://proxy.test/v1/oauth/google-drive/exchange", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        code: "auth-code-123",
        codeVerifier: "v".repeat(48),
        redirectUri: "http://127.0.0.1:54321",
      }),
    }),
    env,
  );
  assert.equal(okEx.status, 200);
  const exJson = (await okEx.json()) as Record<string, unknown>;
  assert.equal(exJson.access_token, "ya29.test-access");
  assert.equal(exJson.refresh_token, "1//test-refresh");
  assert.ok(calls[0].body.includes("client_secret=super-secret-value"));
  assert.ok(calls[0].body.includes("code_verifier=" + "v".repeat(48)));

  // Refreshes token and propagates invalid_grant
  const okRef = await handler(
    new Request("https://proxy.test/v1/oauth/google-drive/refresh", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ refreshToken: "1//test-refresh" }),
    }),
    env,
  );
  assert.equal(okRef.status, 200);
  assert.equal(((await okRef.json()) as Record<string, unknown>).access_token, "ya29.refreshed");

  const expRef = await handler(
    new Request("https://proxy.test/v1/oauth/google-drive/refresh", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ refreshToken: "expired-tok" }),
    }),
    env,
  );
  assert.equal(expRef.status, 400);
  assert.deepEqual(await expRef.json(), { error: "invalid_grant" });
});
