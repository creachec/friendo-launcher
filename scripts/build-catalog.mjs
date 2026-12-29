// Builds the offline index of "Baixar jogos": src-tauri/data/catalog.br.
//
//   node scripts/build-catalog.mjs [cache folder]
//
// It only says which games exist (name, year, tags, studios, players). It has no downloads.
// Sources, all public and without a key:
//  - PC: Steam's store query service;
//  - consoles: Wikidata (CC0) and, for covers and couch players, the libretro thumbnails
//    and database (CC BY-SA 4.0). Both are credited in CREDITS.md.
// What was fetched is kept in the cache folder, so a run that stopped can continue.
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { brotliCompressSync, constants } from "node:zlib";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const cache = process.argv[2] ?? join(tmpdir(), "friendo-catalog");
const UA = "friendo-launcher-catalog-builder/1.0 (+https://github.com/creachec/friendo-launcher)";
mkdirSync(cache, { recursive: true });

async function get(url, kind = "json") {
  const file = join(cache, createHash("sha1").update(url).digest("hex"));
  if (existsSync(file)) {
    try {
      const raw = readFileSync(file, "utf8");
      return kind === "json" ? JSON.parse(raw) : raw;
    } catch {
      try { rmSync(file, { force: true }); } catch {}
    }
  }
  for (let tryNo = 1; ; tryNo++) {
    try {
      const res = await fetch(url, { headers: { "User-Agent": UA }, signal: AbortSignal.timeout(90_000) });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const text = await res.text();
      const value = kind === "json" ? JSON.parse(text) : text;
      const tmp = `${file}.${process.pid}.${Date.now()}.tmp`;
      writeFileSync(tmp, text);
      renameSync(tmp, file);
      return value;
    } catch (err) {
      if (tryNo >= 4) throw new Error(`${url.slice(0, 160)}: ${err.message}`);
      await new Promise((r) => setTimeout(r, 2500 * tryNo));
    }
  }
}

async function pool(items, size, fn) {
  const out = new Array(items.length);
  let next = 0;
  await Promise.all(Array.from({ length: size }, async () => {
    while (next < items.length) {
      const i = next++;
      out[i] = await fn(items[i], i);
    }
  }));
  return out;
}

// ---------------------------------------------------------------- shared rules

// The same bits are read by src-tauri/src/scrapers/catalog_index.rs.
const SINGLE = 1, COOP_ONLINE = 2, PVP_ONLINE = 4, COOP_LOCAL = 8, PVP_LOCAL = 16, CONTROLLER = 32, FREE = 64, PT_BR = 128, PT_BR_AUDIO = 256;
const TAG = { fourLocal: 4840, local: [7368, 3841, 10816], adult: [9130, 24904] };

/** "for up to 4 local players" → 4. Only counts numbers tied to local/couch play, never online. */
function playersInText(text) {
  const words = { two: 2, three: 3, four: 4, five: 5, six: 6, eight: 8 };
  const low = text.toLowerCase();
  const localHint = /\b(?:local(?:ly)?|couch|split[\s-]?screen|shared[\s-]?screen|same[\s-]?(?:screen|pc|keyboard|couch)|offline|hot[\s-]?seat)\b/;
  let most = 0;
  for (const m of low.matchAll(/(?:up to|for|\d\s*(?:-|–|to))\s*(\d{1,2}|two|three|four|five|six|eight)\+?\s*(?:local\s+|couch\s+|split[\s-]?screen\s+)?(?:friends|players)/g)) {
    const start = m.index ?? 0;
    const end = start + m[0].length;
    const after = low.slice(end, end + 24);
    if (/^\s*(?:online|over the internet|network)\b/.test(after)) continue;
    const windowText = low.slice(Math.max(0, start - 36), Math.min(low.length, end + 36));
    if (!localHint.test(windowText)) continue;
    const n = words[m[1]] ?? Number(m[1]);
    if (n >= 2 && n <= 16) most = Math.max(most, n);
  }
  return most;
}

/** 0 = not on one PC, 1 = yes but nobody says how many, 2+ = up to that many. */
function couch(local, four, text) {
  if (!local && !four) return 0;
  return Math.max(four ? 4 : 1, playersInText(text));
}

function plain(title) {
  return title.normalize("NFKD").replace(/[\u0300-\u036f]/g, "").toLowerCase()
    .replace(/^(.*?), (the|a|an|le|la|les|el|los|die|der|das)\b/, "$2 $1").replace(/&/g, " and ").replace(/\b(the|a|an)\b/g, " ").replace(/[^\p{L}\p{N}]+/gu, "");
}

// ------------------------------------------------------------------------- PC

const queryUrl = (start) =>
  "https://api.steampowered.com/IStoreQueryService/Query/v1/?input_json=" + encodeURIComponent(JSON.stringify({
    query: { start, count: 1000, sort: 10, filters: { released_only: true, type_filters: { include_games: true } } },
    context: { language: "english", country_code: "US" },
    data_request: { include_release: true, include_tag_count: 20, include_basic_info: true, include_reviews: true, include_supported_languages: true },
  }));

async function pcGames() {
  const first = await get(queryUrl(0));
  const total = first.response.metadata.total_matching_records;
  const starts = Array.from({ length: Math.ceil(total / 1000) }, (_, i) => i * 1000);
  const seen = new Set();
  const games = [];
  await pool(starts, 8, async (s) => {
    const page = await get(queryUrl(s));
    return (page.response.store_items ?? []).map((g) => {
      if (g.success !== 1 || !g.name || g.release?.is_coming_soon || !g.release?.steam_release_date) return null;
      const adult = g.content_descriptorids ?? [];
      const tags = g.tagids ?? [];
      // Adult-only sexual content stays out, like on a logged-out Steam.
      if (adult.includes(3) || (adult.includes(4) && tags.some((x) => TAG.adult.includes(x)))) return null;
      const modes = new Set([...(g.categories?.supported_player_categoryids ?? []), ...(g.categories?.feature_categoryids ?? []), ...(g.categories?.controller_categoryids ?? [])]);
      const pt = (g.supported_languages ?? []).find((l) => l.elanguage === 22);
      let flags = 0;
      if (modes.has(2)) flags |= SINGLE;
      if (modes.has(38)) flags |= COOP_ONLINE;
      if (modes.has(36)) flags |= PVP_ONLINE;
      if (modes.has(39)) flags |= COOP_LOCAL;
      if (modes.has(37)) flags |= PVP_LOCAL;
      if (modes.has(28)) flags |= CONTROLLER;
      if (g.is_free) flags |= FREE;
      if (pt) flags |= PT_BR;
      if (pt?.full_audio) flags |= PT_BR_AUDIO;
      const local = modes.has(24) || modes.has(37) || modes.has(39) || tags.some((x) => TAG.local.includes(x));
      const names = (list) => [...new Set((list ?? []).map((x) => x.name.trim()).filter(Boolean))].slice(0, 3);
      const review = g.reviews?.summary_filtered ?? {};
      return {
        id: g.id, title: g.name.trim(), day: Math.floor(g.release.steam_release_date / 86400), reviews: review.review_count ?? 0, score: review.percent_positive ?? 0,
        tags: tags.slice(0, 15), dev: names(g.basic_info?.developers), pub: names(g.basic_info?.publishers),
        couch: couch(local, tags.includes(TAG.fourLocal), g.basic_info?.short_description ?? ""), flags,
      };
    });
  }).then((pages) => {
    for (const g of pages.flat()) {
      if (!g || seen.has(g.id)) continue;
      seen.add(g.id);
      games.push(g);
    }
  });
  console.log(`PC: ${games.length} games of ${total} records`);
  return games;
}

// ------------------------------------------------------------------- consoles

// id used by the launcher, name on screen, maker, Wikidata item, libretro name.
const PLATFORMS = [
  ["ps1", "PlayStation", "Sony", "Q10677", "Sony - PlayStation"],
  ["ps2", "PlayStation 2", "Sony", "Q10680", "Sony - PlayStation 2"],
  ["ps3", "PlayStation 3", "Sony", "Q10683", "Sony - PlayStation 3"],
  ["ps4", "PlayStation 4", "Sony", "Q5014725", "Sony - PlayStation 4"],
  ["psp", "PlayStation Portable", "Sony", "Q170325", "Sony - PlayStation Portable"],
  ["vita", "PS Vita", "Sony", "Q188808", "Sony - PlayStation Vita"],
  ["nes", "NES", "Nintendo", "Q172742", "Nintendo - Nintendo Entertainment System"],
  ["snes", "Super Nintendo", "Nintendo", "Q183259", "Nintendo - Super Nintendo Entertainment System"],
  ["n64", "Nintendo 64", "Nintendo", "Q184839", "Nintendo - Nintendo 64"],
  ["gc", "GameCube", "Nintendo", "Q182172", "Nintendo - GameCube"],
  ["wii", "Wii", "Nintendo", "Q8079", "Nintendo - Wii"],
  ["wiiu", "Wii U", "Nintendo", "Q56942", "Nintendo - Wii U"],
  ["gb", "Game Boy", "Nintendo", "Q186437", "Nintendo - Game Boy"],
  ["gbc", "Game Boy Color", "Nintendo", "Q203992", "Nintendo - Game Boy Color"],
  ["gba", "Game Boy Advance", "Nintendo", "Q188642", "Nintendo - Game Boy Advance"],
  ["nds", "Nintendo DS", "Nintendo", "Q170323", "Nintendo - Nintendo DS"],
  ["3ds", "Nintendo 3DS", "Nintendo", "Q203597", "Nintendo - Nintendo 3DS"],
  ["mastersystem", "Master System", "Sega", "Q209868", "Sega - Master System - Mark III"],
  ["genesis", "Mega Drive", "Sega", "Q10676", "Sega - Mega Drive - Genesis"],
  ["gamegear", "Game Gear", "Sega", "Q751719", "Sega - Game Gear"],
  ["saturn", "Sega Saturn", "Sega", "Q200912", "Sega - Saturn"],
  ["dreamcast", "Dreamcast", "Sega", "Q184198", "Sega - Dreamcast"],
  ["xbox_orig", "Xbox", "Microsoft", "Q132020", "Microsoft - Xbox"],
  ["xbox360", "Xbox 360", "Microsoft", "Q48263", "Microsoft - Xbox 360"],
  ["pce", "PC Engine", "NEC", "Q1057377", "NEC - PC Engine - TurboGrafx 16"],
  ["neogeo", "Neo Geo", "SNK", "Q1054350", "SNK - Neo Geo"],
  ["atari2600", "Atari 2600", "Atari", "Q206261", "Atari - 2600"],
];

const sparql = (query) => get("https://query.wikidata.org/sparql?format=json&query=" + encodeURIComponent(query)).then((r) => r.results.bindings);
const qids = (cell) => (cell?.value ? cell.value.split("|").filter(Boolean) : []);
// Names moved to the language "mul" on many items; English still wins.
const NAME = (item, as) => `OPTIONAL{${item} rdfs:label ${as}1 FILTER(lang(${as}1)="en")} OPTIONAL{${item} rdfs:label ${as}2 FILTER(lang(${as}2)="mul")} BIND(COALESCE(${as}1,${as}2) AS ${as})`;

const platformQuery = (q) => `SELECT ?g ?l (MIN(YEAR(?d)) AS ?y) (SAMPLE(?n) AS ?links)
 (GROUP_CONCAT(DISTINCT STRAFTER(STR(?gen),"entity/");separator="|") AS ?genres)
 (GROUP_CONCAT(DISTINCT STRAFTER(STR(?dev),"entity/");separator="|") AS ?devs)
 (GROUP_CONCAT(DISTINCT STRAFTER(STR(?pub),"entity/");separator="|") AS ?pubs)
 (GROUP_CONCAT(DISTINCT STRAFTER(STR(?m),"entity/");separator="|") AS ?modes) WHERE {
 ?g wdt:P31 wd:Q7889; wdt:P400 wd:${q}; wikibase:sitelinks ?n. ${NAME("?g", "?l")}
 OPTIONAL{?g wdt:P577 ?d} OPTIONAL{?g wdt:P136 ?gen} OPTIONAL{?g wdt:P178 ?dev} OPTIONAL{?g wdt:P123 ?pub} OPTIONAL{?g wdt:P404 ?m}
} GROUP BY ?g ?l`;

async function labels(ids) {
  const list = [...new Set(ids)].sort();
  const chunks = Array.from({ length: Math.ceil(list.length / 250) }, (_, i) => list.slice(i * 250, i * 250 + 250));
  const out = new Map();
  for (const rows of await pool(chunks, 4, (c) => sparql(`SELECT ?i ?l WHERE { VALUES ?i {${c.map((q) => `wd:${q}`).join(" ")}} ${NAME("?i", "?l")} }`))) {
    for (const r of rows) if (r.l) out.set(r.i.value.split("/").pop(), r.l.value);
  }
  return out;
}

// Wikidata's genres in the words of the store, so both halves share one list.
const GENRES = [
  [/action.adventure/, 4106], [/metroidvania/, 1628], [/survival horror/, 3978, 1667], [/horror/, 1667], [/first.person shooter/, 1663, 1774], [/third.person shooter/, 3814, 1774],
  [/shoot.*em up|shmup|scrolling shooter/, 4255, 1774], [/run and gun|light gun|shooter|rail shooter/, 1774], [/beat.*em up|brawler/, 4158, 19], [/hack and slash/, 1646, 19], [/fighting/, 1743],
  [/3d platform/, 5395, 1625], [/platform/, 1625], [/action role|action rpg/, 4231, 122], [/tactical role|strategy role/, 21725, 122], [/role.playing|rpg|dungeon crawl/, 122], [/visual novel/, 3799],
  [/real.time strategy/, 1676, 9], [/turn.based strategy/, 1741, 9], [/strategy|tactic|wargame/, 9], [/tower defen/, 1645, 9], [/city.build/, 4328, 599], [/kart|racing|driving/, 699],
  [/football video|soccer|association football/, 1254546, 701], [/basketball/, 1746, 701], [/golf/, 7038, 701], [/tennis/, 5914, 701], [/baseball/, 5727, 701], [/hockey/, 324176, 701], [/wrestling/, 47827, 701], [/skateboard/, 1753, 701],
  [/snowboard/, 28444, 701], [/sport/, 701], [/puzzle|tile.match|sokoban/, 1664], [/rhythm|dance|music/, 1752], [/party/, 7178], [/farm/, 87918, 599], [/life sim|social sim/, 10235, 599], [/dating/, 9551], [/flight|combat flight/, 15045, 599],
  [/simulat|vehicle|god game/, 599], [/stealth/, 1687], [/sandbox/, 3810], [/open world/, 1695], [/survival/, 1662], [/roguelike|roguelite/, 1716], [/card game|collectible card/, 1666], [/board game|chess/, 1770], [/pinball/, 6621], [/quiz|trivia/, 10437],
  [/point.and.click|graphic adventure/, 1698, 21], [/interactive (fiction|movie|film)/, 11014, 21], [/adventure/, 21], [/massively|mmo/, 128], [/battle royale/, 176981], [/arcade/, 1773], [/action/, 19], [/education/, 1036],
];
function genreTags(name) {
  for (const [rule, ...tags] of GENRES) if (rule.test(name.toLowerCase())) return tags;
  return [];
}

const REGIONS = [/\(USA/, /\(World/, /\(.*USA/, /\(Europe/, /\(.*Brazil/, /\(Japan/];
/** Cover file per plain name: a clean USA/World/Europe release wins. */
async function covers(libretro) {
  const repo = libretro.replaceAll(" ", "_");
  const tree = await get(`https://api.github.com/repos/libretro-thumbnails/${repo}/git/trees/master?recursive=1`).catch((e) => (console.warn(`  no covers for ${libretro}: ${e.message}`), { tree: [] }));
  const best = new Map();
  for (const { path, mode } of tree.tree) {
    // A link to another file: the image server answers 404 for them.
    if (mode === "120000") continue;
    const m = /^Named_Boxarts\/(.+)\.png$/.exec(path);
    if (!m || /\((Beta|Proto|Demo|Sample|Pirate|Unl|Aftermarket|Hack|Disc [2-9])/i.test(m[1])) continue;
    const region = REGIONS.findIndex((r) => r.test(m[1]));
    const rank = (region < 0 ? 9 : region) * 100 + Math.min(99, m[1].length);
    const bare = m[1].replace(/\s*[([].*$/, "");
    for (const key of new Set([plain(bare), plain(bare.split(" ~ ")[0])])) if (key && !(best.get(key)?.rank <= rank)) best.set(key, { rank, file: m[1] });
  }
  return best;
}

async function couchPlayers(libretro) {
  const out = new Map();
  const text = await get(`https://raw.githubusercontent.com/libretro/libretro-database/master/metadat/maxusers/${encodeURIComponent(libretro)}.dat`, "text").catch(() => "");
  for (const m of text.matchAll(/comment "([^"]+)"\s+users (\d+)/g)) {
    const key = plain(m[1].replace(/\s*[([].*$/, ""));
    out.set(key, Math.max(out.get(key) ?? 0, Math.min(16, Number(m[2]))));
  }
  return out;
}

async function consoleGames() {
  const rows = await pool(PLATFORMS, 4, ([, , , q]) => sparql(platformQuery(q)));
  const art = await pool(PLATFORMS, 6, ([, , , , name]) => covers(name));
  const users = await pool(PLATFORMS, 6, ([, , , , name]) => couchPlayers(name));
  const wanted = rows.flat().flatMap((r) => [...qids(r.genres), ...qids(r.devs), ...qids(r.pubs)]);
  const name = await labels(wanted);
  const games = [];
  PLATFORMS.forEach(([id, label], p) => {
    const seen = new Set();
    let withArt = 0;
    for (const r of rows[p]) {
      const title = r.l?.value?.trim();
      const key = title && plain(title);
      if (!key || seen.has(key)) continue;
      const genres = [...new Set(qids(r.genres).flatMap((q) => genreTags(name.get(q) ?? "")))];
      const modes = qids(r.modes);
      const max = users[p].get(key) ?? 0;
      // Split screen or hot seat on Wikidata, or 2+ players in the libretro database.
      const local = max > 1 ? max : modes.some((m) => ["Q1342479", "Q6467611"].includes(m)) ? 1 : 0;
      const cover = art[p].get(key)?.file ?? "";
      seen.add(key);
      withArt += cover ? 1 : 0;
      games.push({
        platform: p, title, year: Number(r.y?.value ?? 0), links: Number(r.links.value), tags: genres, cover, couch: local,
        dev: qids(r.devs).map((q) => name.get(q)).filter(Boolean).slice(0, 3), pub: qids(r.pubs).map((q) => name.get(q)).filter(Boolean).slice(0, 3),
        flags: modes.includes("Q208850") ? SINGLE : 0,
      });
    }
    console.log(`  ${id} ${label}: ${seen.size} games, ${withArt} with cover`);
  });
  games.sort((a, b) => Number(Boolean(b.cover)) - Number(Boolean(a.cover)) || b.links - a.links);
  return games;
}

// ----------------------------------------------------------------------- pack

const [tagEn, tagPt, pc, consoles] = await Promise.all([
  get("https://store.steampowered.com/tagdata/populartags/english"), get("https://store.steampowered.com/tagdata/populartags/brazilian"), pcGames(), consoleGames(),
]);
const ptName = new Map(tagPt.map((x) => [x.tagid, x.name.trim()]));
const tags = tagEn.filter((x) => !TAG.adult.includes(x.tagid)).map((x) => [x.tagid, x.name.trim(), ptName.get(x.tagid) ?? x.name.trim()]);
const tagAt = new Map(tags.map(([id], i) => [id, i]));

const uses = new Map();
for (const g of [...pc, ...consoles]) for (const n of [...g.dev, ...g.pub]) uses.set(n, (uses.get(n) ?? 0) + 1);
const names = [...uses].sort((a, b) => b[1] - a[1] || (a[0] < b[0] ? -1 : 1)).map(([n]) => n);
const nameAt = new Map(names.map((n, i) => [n, i]));

const column = (list) => ({
  title: list.map((g) => g.title), tags: list.map((g) => g.tags.map((x) => tagAt.get(x)).filter((x) => x !== undefined)),
  dev: list.map((g) => g.dev.map((n) => nameAt.get(n))), pub: list.map((g) => g.pub.map((n) => nameAt.get(n))), couch: list.map((g) => g.couch), flags: list.map((g) => g.flags),
});
const index = {
  version: 1,
  day: Math.floor(Date.now() / 86_400_000),
  tags, names,
  platforms: PLATFORMS.map(([id, name, maker, , libretro]) => [id, name, maker, libretro]),
  pc: { id: pc.map((g) => g.id), day: pc.map((g) => g.day), reviews: pc.map((g) => g.reviews), score: pc.map((g) => g.score), ...column(pc) },
  consoles: { platform: consoles.map((g) => g.platform), year: consoles.map((g) => g.year), cover: consoles.map((g) => g.cover), ...column(consoles) },
};
const json = Buffer.from(JSON.stringify(index));
const out = join(root, "src-tauri", "data", "catalog.br");
mkdirSync(dirname(out), { recursive: true });
writeFileSync(out, brotliCompressSync(json, { params: { [constants.BROTLI_PARAM_QUALITY]: 10, [constants.BROTLI_PARAM_LGWIN]: 24, [constants.BROTLI_PARAM_SIZE_HINT]: json.length } }));
console.log(`${pc.length} PC + ${consoles.length} console games, ${tags.length} tags, ${names.length} studios: ${(json.length / 1e6).toFixed(1)} MB of JSON in ${(readFileSync(out).length / 1e6).toFixed(2)} MB`);
