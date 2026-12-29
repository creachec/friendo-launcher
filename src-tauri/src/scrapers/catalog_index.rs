//! The offline index of "Baixar jogos": which games exist, with everything the filters need.
//! `scripts/build-catalog.mjs` writes `data/catalog.br`; once a day the newest and the most
//! popular games of the store are added on top. It has no downloads: whether a game can be
//! downloaded is asked to the sources the user added.
use crate::downloads::matcher::GameKey;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, RwLock};
use std::time::{Duration, Instant};

static INDEX_GENERATION: AtomicU64 = AtomicU64::new(1);
const STORE_CARD_TTL: Duration = Duration::from_secs(3600);

static DATA: &[u8] = include_bytes!("../../data/catalog.br");

pub const PAGE: usize = 30;
const MAX_PAGE: usize = 120;
const FACET_NAMES: usize = 60;
const DAY: i64 = 86_400;

// The same bits are written by scripts/build-catalog.mjs.
const SINGLE: u16 = 1;
const COOP_ONLINE: u16 = 2;
const PVP_ONLINE: u16 = 4;
const COOP_LOCAL: u16 = 8;
const PVP_LOCAL: u16 = 16;
const CONTROLLER: u16 = 32;
const FREE: u16 = 64;
const PT_BR: u16 = 128;
const PT_BR_AUDIO: u16 = 256;
const FEATURES: [(&str, u16); 9] = [
    ("coopLocal", COOP_LOCAL),
    ("pvpLocal", PVP_LOCAL),
    ("coopOnline", COOP_ONLINE),
    ("pvpOnline", PVP_ONLINE),
    ("single", SINGLE),
    ("controller", CONTROLLER),
    ("ptBr", PT_BR),
    ("ptBrAudio", PT_BR_AUDIO),
    ("free", FREE),
];
const ADULT_TAGS: [u64; 2] = [9130, 24904];
const LOCAL_TAGS: [u64; 3] = [7368, 3841, 10816];
const FOUR_LOCAL_TAG: u64 = 4840;

/// Store tags that name a kind of game. The rest are listed as tags.
const GENRES: &[u32] = &[
    19, 21, 4106, 122, 4231, 4474, 4434, 21725, 9, 1676, 1741, 4364, 599, 597, 492, 128, 1754, 699, 1644, 701, 1743, 4158, 1774, 1663, 3814, 4255,
    4637, 176981, 1625, 5395, 1628, 1664, 1667, 3978, 1662, 1695, 3810, 1716, 3959, 1720, 1646, 29482, 1687, 3799, 1698, 5900, 1645, 1718, 4328, 87918,
    10235, 1666, 791774, 1770, 1752, 7178, 6621, 10437, 15045, 1773, 1036, 1254546, 1746, 5914, 7038, 1753,
];

#[derive(Deserialize)]
struct Raw {
    day: i64,
    tags: Vec<(u32, String, String)>,
    names: Vec<String>,
    platforms: Vec<(String, String, String, String)>,
    pc: RawPc,
    consoles: RawConsoles,
}

#[derive(Deserialize)]
struct RawPc {
    id: Vec<u32>,
    day: Vec<i64>,
    reviews: Vec<u32>,
    score: Vec<u8>,
    title: Vec<String>,
    tags: Vec<Box<[u16]>>,
    dev: Vec<Box<[u32]>>,
    #[serde(rename = "pub")]
    publisher: Vec<Box<[u32]>>,
    couch: Vec<u8>,
    flags: Vec<u16>,
}

#[derive(Deserialize)]
struct RawConsoles {
    platform: Vec<u8>,
    year: Vec<u16>,
    cover: Vec<String>,
    title: Vec<String>,
    tags: Vec<Box<[u16]>>,
    dev: Vec<Box<[u32]>>,
    #[serde(rename = "pub")]
    publisher: Vec<Box<[u32]>>,
    couch: Vec<u8>,
    flags: Vec<u16>,
}

/// A game the daily refresh read from the store.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fresh {
    id: u32,
    title: String,
    day: i64,
    /// When this entry was fetched from the store, in days since 1970 (0 for legacy overlays).
    #[serde(default)]
    fetched_day: i64,
    reviews: u32,
    score: u8,
    tags: Vec<u32>,
    dev: Vec<String>,
    publisher: Vec<String>,
    couch: u8,
    flags: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct RefreshResume {
    next_page: u32,
    since: i64,
    target_day: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Overlay {
    /// When the last completed daily refresh finished, in days since 1970.
    day: i64,
    /// Latest day through which the newest-releases window was scanned completely without
    /// hitting the 12-page cap. Used to compute `since` safely instead of `max(g.day)`.
    #[serde(default)]
    covered_until: i64,
    /// Saved progress when the 12-page cap interrupted scanning before reaching `since`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    resume: Option<RefreshResume>,
    /// The store's popularity order, the first of it.
    popular: Vec<u32>,
    games: Vec<Fresh>,
}

struct Game {
    app_id: u32,
    title: String,
    /// The title as it is searched: lower case, no accents, single spaces.
    plain: String,
    year: u16,
    day: i64,
    reviews: u32,
    score: u8,
    tags: Box<[u16]>,
    dev: Box<[u32]>,
    publisher: Box<[u32]>,
    /// 0 = not on one PC, 1 = yes but nobody says how many, 2+ = up to that many.
    couch: u8,
    flags: u16,
    platform: Option<u8>,
    cover: String,
}

struct Table {
    /// In popularity order.
    games: Vec<Game>,
    keys: OnceLock<Vec<GameKey>>,
}

struct Tag {
    id: u32,
    en: String,
    pt: String,
    genre: bool,
}

struct Platform {
    id: String,
    name: String,
    maker: String,
    libretro: String,
}

pub struct Index {
    generation: u64,
    built: i64,
    tags: Vec<Tag>,
    names: Vec<String>,
    platforms: Vec<Platform>,
    pc: Table,
    consoles: Table,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    #[default]
    Pc,
    Consoles,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Sort {
    #[default]
    Popular,
    Newest,
    Oldest,
    Az,
    Za,
    BestRated,
    WorstRated,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Filters {
    pub mode: Mode,
    pub text: String,
    pub sort: Sort,
    pub year_from: Option<u16>,
    pub year_to: Option<u16>,
    /// All of them.
    pub genres: Vec<u32>,
    /// All of them.
    pub tags: Vec<u32>,
    /// All of them.
    pub features: Vec<String>,
    /// Any of them.
    pub platforms: Vec<String>,
    /// Any of them.
    pub developers: Vec<String>,
    /// Any of them.
    pub publishers: Vec<String>,
    /// Any of the user's sources.
    pub sources: Vec<String>,
    /// At least this many players on one PC; 0 = does not matter.
    pub players: u8,
    pub page: usize,
    pub page_size: Option<usize>,
    /// Narrows the long lists of the panel, not the games.
    pub developer_text: String,
    pub publisher_text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    pub key: String,
    pub app_id: Option<u32>,
    pub title: String,
    pub year: Option<u16>,
    pub image: Option<String>,
    pub platform: Option<String>,
    pub platform_name: Option<String>,
    pub players: u8,
    pub score: Option<u8>,
    pub reviews: u32,
    pub features: Vec<&'static str>,
    pub genres: Vec<String>,
    pub developer: Option<String>,
    pub publisher: Option<String>,
    /// Names of the user's sources that have it.
    pub sources: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Count<T> {
    pub id: T,
    pub name: String,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlatformCount {
    pub id: String,
    pub name: String,
    pub maker: String,
    pub count: u32,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Facets {
    pub years: Vec<(u16, u32)>,
    pub genres: Vec<Count<u32>>,
    pub tags: Vec<Count<u32>>,
    pub features: Vec<Count<String>>,
    /// Games for 2, 3 and 4 or more players on one PC.
    pub players: [u32; 3],
    pub platforms: Vec<PlatformCount>,
    pub sources: Vec<Count<String>>,
    pub developers: Vec<Count<String>>,
    pub developers_total: usize,
    pub publishers: Vec<Count<String>>,
    pub publishers_total: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub total: usize,
    pub page: usize,
    pub page_size: usize,
    pub items: Vec<Card>,
    pub facets: Facets,
}

/// Which games of a table one source has, as bits.
pub struct Presence {
    pub id: String,
    pub name: String,
    pub bits: Arc<Vec<u64>>,
}

impl Presence {
    fn has(&self, i: usize) -> bool {
        self.bits.get(i / 64).is_some_and(|w| w >> (i % 64) & 1 == 1)
    }
}

fn plain(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    for c in title.chars().flat_map(char::to_lowercase) {
        let c = match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' | 'ā' => 'a',
            'é' | 'è' | 'ê' | 'ë' | 'ē' => 'e',
            'í' | 'ì' | 'î' | 'ï' | 'ī' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' => 'o',
            'ú' | 'ù' | 'û' | 'ü' | 'ū' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            '\'' | '’' | '™' | '®' | '©' => continue,
            c if c.is_alphanumeric() => c,
            _ => ' ',
        };
        if c != ' ' || !out.ends_with(' ') {
            out.push(c);
        }
    }
    out.trim().to_string()
}

fn year_of(day: i64) -> u16 {
    use chrono::Datelike;
    chrono::DateTime::from_timestamp(day * DAY, 0).map(|d| d.year().clamp(0, 9999) as u16).unwrap_or(0)
}

/// How well a title answers what was typed; `None` = not at all.
fn text_score(title: &str, words: &[&str]) -> Option<u8> {
    if words.is_empty() {
        return Some(0);
    }
    if !words.iter().all(|w| title.contains(w)) {
        return None;
    }
    let whole = words.join(" ");
    Some(if title == whole {
        4
    } else if title.starts_with(&whole) {
        3
    } else if words.iter().all(|w| title.split(' ').any(|t| t.starts_with(w))) {
        2
    } else {
        1
    })
}

/// "for up to 4 players" → 4.
fn players_in_text(text: &str) -> u8 {
    static RULE: OnceLock<Option<regex::Regex>> = OnceLock::new();
    let rule = RULE.get_or_init(|| {
        regex::Regex::new(r"(?:up to|for|\d\s*(?:-|–|to))\s*(\d{1,2}|two|three|four|five|six|eight)\+?\s*(?:local\s+|couch\s+)?(?:friends|players)").ok()
    });
    let Some(rule) = rule else { return 0 };
    rule.captures_iter(&text.to_lowercase())
        .filter_map(|m| match &m[1] {
            "two" => Some(2),
            "three" => Some(3),
            "four" => Some(4),
            "five" => Some(5),
            "six" => Some(6),
            "eight" => Some(8),
            n => n.parse().ok(),
        })
        .filter(|n| (2..=16).contains(n))
        .max()
        .unwrap_or(0)
}

/// One game of the store's query service; `None` for what does not belong in the list.
fn parse_store_item(item: &Value) -> Option<Fresh> {
    let id = u32::try_from(item["id"].as_u64()?).ok()?;
    let title = item["name"].as_str()?.trim().to_string();
    let released = item["release"]["steam_release_date"].as_i64().filter(|d| *d > 0)?;
    if title.is_empty() || item["success"].as_u64() != Some(1) || item["release"]["is_coming_soon"].as_bool() == Some(true) {
        return None;
    }
    let numbers = |v: &Value| v.as_array().into_iter().flatten().filter_map(Value::as_u64).collect::<Vec<_>>();
    let tags = numbers(&item["tagids"]);
    let adult = numbers(&item["content_descriptorids"]);
    if adult.contains(&3) || (adult.contains(&4) && tags.iter().any(|t| ADULT_TAGS.contains(t))) {
        return None;
    }
    let modes: HashSet<u64> = ["supported_player_categoryids", "feature_categoryids", "controller_categoryids"]
        .iter()
        .flat_map(|k| numbers(&item["categories"][k]))
        .collect();
    let portuguese = item["supported_languages"].as_array().into_iter().flatten().find(|l| l["elanguage"].as_u64() == Some(22));
    let mut flags = 0;
    for (category, bit) in [(2, SINGLE), (38, COOP_ONLINE), (36, PVP_ONLINE), (39, COOP_LOCAL), (37, PVP_LOCAL), (28, CONTROLLER)] {
        if modes.contains(&category) {
            flags |= bit;
        }
    }
    if item["is_free"].as_bool() == Some(true) {
        flags |= FREE;
    }
    if let Some(l) = portuguese {
        flags |= PT_BR;
        if l["full_audio"].as_bool() == Some(true) {
            flags |= PT_BR_AUDIO;
        }
    }
    let four = tags.contains(&FOUR_LOCAL_TAG);
    let local = four || [24, 37, 39].iter().any(|c| modes.contains(c)) || tags.iter().any(|t| LOCAL_TAGS.contains(t));
    let text = item["basic_info"]["short_description"].as_str().unwrap_or("");
    let names = |v: &Value| v.as_array().into_iter().flatten().filter_map(|n| n["name"].as_str()).map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).take(3).collect();
    let review = &item["reviews"]["summary_filtered"];
    Some(Fresh {
        id,
        title,
        day: released / DAY,
        fetched_day: 0,
        reviews: review["review_count"].as_u64().unwrap_or(0) as u32,
        score: review["percent_positive"].as_u64().unwrap_or(0).min(100) as u8,
        tags: tags.iter().take(15).map(|t| *t as u32).collect(),
        dev: names(&item["basic_info"]["developers"]),
        publisher: names(&item["basic_info"]["publishers"]),
        couch: if local { players_in_text(text).max(if four { 4 } else { 1 }) } else { 0 },
        flags,
    })
}

impl Index {
    fn read(overlay: Option<Overlay>) -> Result<Self> {
        let mut json = Vec::with_capacity(16 << 20);
        brotli_decompressor::BrotliDecompress(&mut &DATA[..], &mut json).context("catalogue index")?;
        Self::new(serde_json::from_slice(&json)?, overlay)
    }

    fn new(raw: Raw, overlay: Option<Overlay>) -> Result<Self> {
        let genres: HashSet<u32> = GENRES.iter().copied().collect();
        let tags: Vec<Tag> = raw.tags.into_iter().map(|(id, en, pt)| Tag { id, en, pt, genre: genres.contains(&id) }).collect();
        let mut names = raw.names;
        let p = raw.pc;
        let n = p.id.len();
        let c = raw.consoles;
        let m = c.title.len();
        let same = [p.day.len(), p.reviews.len(), p.score.len(), p.title.len(), p.tags.len(), p.dev.len(), p.publisher.len(), p.couch.len(), p.flags.len()].iter().all(|l| *l == n)
            && [c.platform.len(), c.year.len(), c.cover.len(), c.tags.len(), c.dev.len(), c.publisher.len(), c.couch.len(), c.flags.len()].iter().all(|l| *l == m);
        anyhow::ensure!(same, "catalogue index with columns of different sizes");

        let mut games: Vec<Game> = Vec::with_capacity(n);
        let columns = p.id.into_iter().zip(p.title).zip(p.day).zip(p.reviews).zip(p.score).zip(p.tags).zip(p.dev).zip(p.publisher).zip(p.couch).zip(p.flags);
        for (((((((((app_id, title), day), reviews), score), tags), dev), publisher), couch), flags) in columns {
            games.push(Game { app_id, plain: plain(&title), title, year: year_of(day), day, reviews, score, tags, dev, publisher, couch, flags, platform: None, cover: String::new() });
        }
        if let Some(o) = overlay {
            merge(&mut games, o, raw.day, &tags, &mut names);
        }
        let mut consoles = Vec::with_capacity(m);
        let columns = c.platform.into_iter().zip(c.title).zip(c.year).zip(c.cover).zip(c.tags).zip(c.dev).zip(c.publisher).zip(c.couch).zip(c.flags);
        for ((((((((platform, title), year), cover), tags), dev), publisher), couch), flags) in columns {
            consoles.push(Game { app_id: 0, plain: plain(&title), title, year, day: 0, reviews: 0, score: 0, tags, dev, publisher, couch, flags, platform: Some(platform), cover });
        }
        Ok(Self {
            generation: INDEX_GENERATION.fetch_add(1, Ordering::Relaxed),
            built: raw.day,
            tags,
            names,
            platforms: raw.platforms.into_iter().map(|(id, name, maker, libretro)| Platform { id, name, maker, libretro }).collect(),
            pc: Table { games, keys: OnceLock::new() },
            consoles: Table { games: consoles, keys: OnceLock::new() },
        })
    }

    fn table(&self, mode: Mode) -> &Table {
        match mode {
            Mode::Pc => &self.pc,
            Mode::Consoles => &self.consoles,
        }
    }

    /// How the sources look for each game, made once.
    pub fn keys(&self, mode: Mode) -> &[GameKey] {
        let table = self.table(mode);
        table.keys.get_or_init(|| {
            table
                .games
                .iter()
                .map(|g| match g.platform.and_then(|p| self.platforms.get(p as usize)) {
                    Some(p) => GameKey::console(&g.title, &p.id),
                    None => GameKey::pc(&g.title, Some(&g.app_id.to_string())),
                })
                .collect()
        })
    }

    fn tag_name(&self, i: u16, english: bool) -> Option<&str> {
        self.tags.get(i as usize).map(|t| if english { t.en.as_str() } else { t.pt.as_str() })
    }

    fn card(&self, i: usize, g: &Game, english: bool, presence: &[Presence]) -> Card {
        let platform = g.platform.and_then(|p| self.platforms.get(p as usize));
        let name = |list: &[u32]| list.first().and_then(|n| self.names.get(*n as usize)).cloned();
        Card {
            key: platform.map_or_else(|| format!("pc:{}", g.app_id), |p| format!("{}:{}", p.id, g.plain)),
            app_id: platform.is_none().then_some(g.app_id),
            title: g.title.clone(),
            year: (g.year > 0).then_some(g.year),
            image: platform.filter(|_| !g.cover.is_empty()).map(|p| format!("https://thumbnails.libretro.com/{}/Named_Boxarts/{}.png", encode(&p.libretro), encode(&g.cover))),
            platform: platform.map(|p| p.id.clone()),
            platform_name: platform.map(|p| p.name.clone()),
            players: g.couch,
            score: (g.reviews > 0).then_some(g.score),
            reviews: g.reviews,
            features: FEATURES.iter().filter(|(_, bit)| g.flags & bit != 0).map(|(id, _)| *id).collect(),
            genres: g.tags.iter().filter(|t| self.tags.get(**t as usize).is_some_and(|t| t.genre)).filter_map(|t| self.tag_name(*t, english)).take(3).map(str::to_string).collect(),
            developer: name(&g.dev),
            publisher: name(&g.publisher),
            sources: presence.iter().filter(|p| p.has(i)).map(|p| p.name.clone()).collect(),
        }
    }

    pub fn find(&self, f: &Filters, locale: &str, presence: &[Presence]) -> Found {
        // What keeps a game out. A list of the panel counts the games that only itself keeps
        // out, so it always shows what picking another of its options would bring.
        const YEAR: u8 = 1;
        const PLATFORM: u8 = 2;
        const PLAYERS: u8 = 4;
        const SOURCE: u8 = 8;
        const DEV: u8 = 16;
        const PUB: u8 = 32;

        let english = crate::i18n::is_english(locale);
        let games = &self.table(f.mode).games;
        let query = plain(&f.text);
        let words: Vec<&str> = query.split(' ').filter(|w| !w.is_empty()).collect();
        let tag_at: HashMap<u32, u16> = self.tags.iter().enumerate().map(|(i, t)| (t.id, i as u16)).collect();
        // A tag this version does not know matches nothing, instead of being ignored.
        let wanted_tags: Vec<u16> = f.genres.iter().chain(&f.tags).map(|t| tag_at.get(t).copied().unwrap_or(u16::MAX)).collect();
        let wanted_flags = f.features.iter().filter_map(|id| FEATURES.iter().find(|(k, _)| k == id)).fold(0, |bits, (_, bit)| bits | bit);
        let ids = |list: &[String]| -> HashSet<u32> {
            let wanted: HashSet<&str> = list.iter().map(String::as_str).collect();
            if wanted.is_empty() { HashSet::new() } else { self.names.iter().enumerate().filter(|(_, n)| wanted.contains(n.as_str())).map(|(i, _)| i as u32).collect() }
        };
        let (devs, pubs) = (ids(&f.developers), ids(&f.publishers));
        let platforms: Vec<u8> = self.platforms.iter().enumerate().filter(|(_, p)| f.platforms.contains(&p.id)).map(|(i, _)| i as u8).collect();
        let sources: Vec<&Presence> = presence.iter().filter(|p| f.sources.contains(&p.id)).collect();
        let (from, to) = (f.year_from.unwrap_or(0), f.year_to.unwrap_or(u16::MAX));
        let any_year = f.year_from.is_none() && f.year_to.is_none();
        let fits = |couch: u8, players: u8| players < 2 || couch >= players || (players == 2 && couch > 0);

        let mut hits: Vec<(u8, u32)> = Vec::new();
        let mut years = vec![0u32; 10_000];
        let mut tag_counts = vec![0u32; self.tags.len()];
        let mut feature_counts = [0u32; FEATURES.len()];
        let mut players = [0u32; 3];
        let mut platform_counts = vec![0u32; self.platforms.len()];
        let mut source_counts = vec![0u32; presence.len()];
        let mut dev_counts = vec![0u32; self.names.len()];
        let mut pub_counts = vec![0u32; self.names.len()];
        for (i, g) in games.iter().enumerate() {
            if g.flags & wanted_flags != wanted_flags || !wanted_tags.iter().all(|t| g.tags.contains(t)) {
                continue;
            }
            let Some(score) = text_score(&g.plain, &words) else { continue };
            let mut out = 0;
            if !any_year && !(from..=to).contains(&g.year) {
                out |= YEAR;
            }
            if !f.platforms.is_empty() && !g.platform.is_some_and(|p| platforms.contains(&p)) {
                out |= PLATFORM;
            }
            if !fits(g.couch, f.players) {
                out |= PLAYERS;
            }
            if !f.sources.is_empty() && !sources.iter().any(|s| s.has(i)) {
                out |= SOURCE;
            }
            if !f.developers.is_empty() && !g.dev.iter().any(|d| devs.contains(d)) {
                out |= DEV;
            }
            if !f.publishers.is_empty() && !g.publisher.iter().any(|d| pubs.contains(d)) {
                out |= PUB;
            }
            if out == 0 {
                hits.push((score, i as u32));
                for t in &g.tags {
                    if let Some(n) = tag_counts.get_mut(*t as usize) {
                        *n += 1;
                    }
                }
                for (n, (_, bit)) in feature_counts.iter_mut().zip(FEATURES) {
                    *n += u32::from(g.flags & bit != 0);
                }
            }
            if out & !YEAR == 0 && g.year > 0 {
                years[(g.year as usize).min(9_999)] += 1;
            }
            if out & !PLATFORM == 0 {
                if let Some(n) = g.platform.and_then(|p| platform_counts.get_mut(p as usize)) {
                    *n += 1;
                }
            }
            if out & !PLAYERS == 0 {
                for (slot, n) in players.iter_mut().enumerate() {
                    *n += u32::from(fits(g.couch, slot as u8 + 2));
                }
            }
            if out & !SOURCE == 0 {
                for (n, s) in source_counts.iter_mut().zip(presence) {
                    *n += u32::from(s.has(i));
                }
            }
            for (group, list, counts) in [(DEV, &g.dev, &mut dev_counts), (PUB, &g.publisher, &mut pub_counts)] {
                if out & !group == 0 {
                    for d in list.iter() {
                        if let Some(n) = counts.get_mut(*d as usize) {
                            *n += 1;
                        }
                    }
                }
            }
        }

        let game = |i: u32| &games[i as usize];
        // The table is already in popularity order: a stable sort keeps it inside ties.
        match f.sort {
            Sort::Popular => hits.sort_by_key(|(score, _)| std::cmp::Reverse(*score)),
            Sort::Newest => hits.sort_by_key(|(_, i)| std::cmp::Reverse((game(*i).year, game(*i).day))),
            Sort::Oldest => hits.sort_by_key(|(_, i)| (game(*i).year == 0, game(*i).year, game(*i).day)),
            Sort::Az => hits.sort_by(|a, b| game(a.1).plain.cmp(&game(b.1).plain)),
            Sort::Za => hits.sort_by(|a, b| game(b.1).plain.cmp(&game(a.1).plain)),
            Sort::BestRated => hits.sort_by(|a, b| confidence(game(b.1)).total_cmp(&confidence(game(a.1)))),
            // Games nobody reviewed are not the worst ones.
            Sort::WorstRated => hits.sort_by_key(|(_, i)| (game(*i).reviews < 10, game(*i).score)),
        }

        let page_size = f.page_size.unwrap_or(PAGE).clamp(1, MAX_PAGE);
        let items = hits.iter().skip(f.page.saturating_mul(page_size)).take(page_size).map(|(_, i)| self.card(*i as usize, game(*i), english, presence)).collect();
        let list = |genre: bool, picked: &[u32]| {
            let mut out: Vec<Count<u32>> = self
                .tags
                .iter()
                .zip(&tag_counts)
                .filter(|(t, n)| t.genre == genre && (**n > 0 || picked.contains(&t.id)))
                .map(|(t, n)| Count { id: t.id, name: if english { t.en.clone() } else { t.pt.clone() }, count: *n })
                .collect();
            out.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
            out
        };
        let (developers, developers_total) = self.studios(&dev_counts, &f.developer_text, &f.developers);
        let (publishers, publishers_total) = self.studios(&pub_counts, &f.publisher_text, &f.publishers);
        Found {
            total: hits.len(),
            page: f.page,
            page_size,
            items,
            facets: Facets {
                years: years.iter().enumerate().filter(|(_, n)| **n > 0).map(|(y, n)| (y as u16, *n)).collect(),
                genres: list(true, &f.genres),
                tags: list(false, &f.tags),
                features: FEATURES.iter().zip(feature_counts).map(|((id, _), count)| Count { id: id.to_string(), name: String::new(), count }).collect(),
                players,
                platforms: if f.mode == Mode::Consoles {
                    self.platforms.iter().zip(platform_counts).map(|(p, count)| PlatformCount { id: p.id.clone(), name: p.name.clone(), maker: p.maker.clone(), count }).collect()
                } else {
                    vec![]
                },
                sources: presence.iter().zip(source_counts).map(|(s, count)| Count { id: s.id.clone(), name: s.name.clone(), count }).collect(),
                developers,
                developers_total,
                publishers,
                publishers_total,
            },
        }
    }

    /// The studios with more games, the picked ones first.
    fn studios(&self, counts: &[u32], text: &str, picked: &[String]) -> (Vec<Count<String>>, usize) {
        let text = plain(text);
        let mut found: Vec<(bool, u32, usize)> = counts
            .iter()
            .enumerate()
            .filter_map(|(i, n)| {
                let chosen = !picked.is_empty() && picked.contains(&self.names[i]);
                (chosen || (*n > 0 && (text.is_empty() || plain(&self.names[i]).contains(&text)))).then_some((chosen, *n, i))
            })
            .collect();
        let total = found.len();
        found.sort_by_key(|(chosen, n, i)| (!chosen, std::cmp::Reverse(*n), *i));
        found.truncate(FACET_NAMES);
        (found.into_iter().map(|(_, count, i)| Count { id: self.names[i].clone(), name: self.names[i].clone(), count }).collect(), total)
    }
}

/// Lower bound of the approval (Wilson): 98% of 5,000 beats 100% of 3.
fn confidence(g: &Game) -> f64 {
    let n = f64::from(g.reviews);
    if n < 1.0 {
        return -1.0;
    }
    let p = f64::from(g.score) / 100.0;
    let z = 1.96;
    (p + z * z / (2.0 * n) - z * ((p * (1.0 - p) + z * z / (4.0 * n)) / n).sqrt()) / (1.0 + z * z / n)
}

fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~()!".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Puts what the refresh read on top of the index.
/// Entries fetched before `built` never overwrite games already present in the newer embedded index.
fn merge(games: &mut Vec<Game>, overlay: Overlay, built: i64, tags: &[Tag], names: &mut Vec<String>) {
    let tag_at: HashMap<u32, u16> = tags.iter().enumerate().map(|(i, t)| (t.id, i as u16)).collect();
    let mut name_at: HashMap<String, u32> = names.iter().enumerate().map(|(i, n)| (n.clone(), i as u32)).collect();
    let mut name = |n: &String| {
        *name_at.entry(n.clone()).or_insert_with(|| {
            names.push(n.clone());
            names.len() as u32 - 1
        })
    };
    let mut at: HashMap<u32, usize> = games.iter().enumerate().map(|(i, g)| (g.app_id, i)).collect();
    let known = games.len();
    for f in overlay.games {
        let seen_day = if f.fetched_day > 0 { f.fetched_day } else { overlay.day };
        if at.contains_key(&f.id) && seen_day < built {
            continue;
        }
        let game = Game {
            app_id: f.id,
            plain: plain(&f.title),
            title: f.title,
            year: year_of(f.day),
            day: f.day,
            reviews: f.reviews,
            score: f.score,
            tags: f.tags.iter().filter_map(|t| tag_at.get(t).copied()).collect(),
            dev: f.dev.iter().map(&mut name).collect(),
            publisher: f.publisher.iter().map(&mut name).collect(),
            couch: f.couch,
            flags: f.flags,
            platform: None,
            cover: String::new(),
        };
        match at.get(&f.id) {
            Some(i) => games[*i] = game,
            None => {
                at.insert(f.id, games.len());
                games.push(game);
            }
        }
    }
    // Today's popular games first, then the order of the index. Ignore popularity ordering from an
    // overlay older than the embedded index so an app update's fresher ranking is preserved.
    let popular: HashMap<u32, usize> = if overlay.day >= built {
        overlay.popular.iter().enumerate().map(|(i, id)| (*id, i)).collect()
    } else {
        HashMap::new()
    };
    let mut order: Vec<(usize, usize, bool)> = Vec::with_capacity(games.len());
    for (i, g) in games.iter().enumerate() {
        let place = if i < known { i } else { games[..known].iter().position(|k| k.reviews <= g.reviews).unwrap_or(known) };
        order.push((popular.get(&g.app_id).copied().unwrap_or(usize::MAX), place, i < known));
    }
    let mut sorted: Vec<((usize, usize, bool), Game)> = order.into_iter().zip(std::mem::take(games)).collect();
    sorted.sort_by_key(|(place, _)| *place);
    games.extend(sorted.into_iter().map(|(_, g)| g));
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn today() -> i64 {
    chrono::Utc::now().timestamp() / DAY
}

type PresenceKey = (u64, String, i64, Mode);

/// The index in memory, read the first time it is needed.
pub struct Catalog {
    file: PathBuf,
    index: RwLock<Option<Arc<Index>>>,
    presence: Mutex<HashMap<PresenceKey, Arc<Vec<u64>>>>,
    refreshing: tokio::sync::Mutex<()>,
}

impl Catalog {
    pub fn new(data_dir: &Path) -> Self {
        Self { file: data_dir.join("catalog-new.json"), index: RwLock::new(None), presence: Mutex::default(), refreshing: tokio::sync::Mutex::new(()) }
    }

    fn overlay(&self) -> Option<Overlay> {
        serde_json::from_slice(&std::fs::read(&self.file).ok()?).ok()
    }

    pub fn index(&self) -> Result<Arc<Index>> {
        if let Some(index) = self.index.read().unwrap_or_else(|e| e.into_inner()).as_ref() {
            return Ok(index.clone());
        }
        let mut slot = self.index.write().unwrap_or_else(|e| e.into_inner());
        if let Some(index) = slot.as_ref() {
            return Ok(index.clone());
        }
        let index = Arc::new(Index::read(self.overlay())?);
        *slot = Some(index.clone());
        Ok(index)
    }

    /// Which games each source has. Asked once per source until the source changes.
    pub fn presence(&self, index: &Index, mode: Mode, sources: Vec<(String, String, i64, Arc<crate::downloads::source::Loaded>)>) -> Vec<Presence> {
        let mut kept = lock(&self.presence);
        let gen = index.generation;
        kept.retain(|(g, id, at, _), _| *g == gen && sources.iter().any(|(k, _, t, _)| k == id && t == at));
        sources
            .into_iter()
            .map(|(id, name, updated_at, loaded)| {
                let bits = kept
                    .entry((gen, id.clone(), updated_at, mode))
                    .or_insert_with(|| {
                        let keys = index.keys(mode);
                        let mut bits = vec![0u64; keys.len().div_ceil(64)];
                        for (i, key) in keys.iter().enumerate() {
                            if loaded.has(key) {
                                bits[i / 64] |= 1 << (i % 64);
                            }
                        }
                        Arc::new(bits)
                    })
                    .clone();
                Presence { id, name, bits }
            })
            .collect()
    }

    /// Reads the newest and the most popular games of the store, once a day.
    /// Returns whether the index changed. Offline, the one we have keeps working.
    pub async fn refresh(&self) -> Result<bool> {
        let _one = self.refreshing.lock().await;
        let old = self.overlay().unwrap_or_default();
        let built = self.index()?.built;
        let Some(overlay) = compute_refresh_overlay(old, built, today(), store_page).await? else {
            return Ok(false);
        };
        let part = self.file.with_extension("part");
        std::fs::write(&part, serde_json::to_vec(&overlay)?)?;
        std::fs::rename(&part, &self.file)?;
        let index = tokio::task::spawn_blocking(move || Index::read(Some(overlay))).await??;
        *self.index.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(index));
        lock(&self.presence).clear();
        Ok(true)
    }
}

const MAX_NEWEST_PAGES_PER_RUN: u32 = 12;

/// Pure refresh step: fetches popular + up to `MAX_NEWEST_PAGES_PER_RUN` newest pages.
/// Tracks `covered_until` (never inferred from `max(g.day)`) and saves `resume` when the
/// 12-page cap stops before reaching `since` so the unread gap is completed on the next run.
async fn compute_refresh_overlay<F, Fut>(
    old: Overlay,
    built: i64,
    now_day: i64,
    mut fetch_page: F,
) -> Result<Option<Overlay>>
where
    F: FnMut(u32, u32) -> Fut,
    Fut: std::future::Future<Output = Result<Vec<Fresh>>>,
{
    if old.day >= now_day && old.resume.is_none() {
        return Ok(None);
    }

    let (start_page, since, target_day) = match old.resume {
        Some(r) => (r.next_page, r.since, r.target_day),
        None => (0, old.covered_until.max(built) - 7, now_day),
    };

    let mut games: HashMap<u32, Fresh> = old
        .games
        .into_iter()
        .map(|mut g| {
            if g.fetched_day == 0 {
                g.fetched_day = old.day;
            }
            (g.id, g)
        })
        .collect();

    let order = if old.resume.is_some() && !old.popular.is_empty() && old.day >= now_day {
        old.popular
    } else {
        let popular = fetch_page(10, 0).await?;
        if popular.is_empty() {
            return Ok(None);
        }
        let mut order = Vec::with_capacity(popular.len());
        for mut g in popular {
            g.fetched_day = now_day;
            order.push(g.id);
            games.insert(g.id, g);
        }
        order
    };

    let mut completed = false;
    for step in 0..MAX_NEWEST_PAGES_PER_RUN {
        let page = start_page + step;
        let new = fetch_page(40, page * 500).await?;
        let done = new.is_empty() || new.iter().any(|g| g.day < since);
        for mut g in new {
            g.fetched_day = now_day;
            games.insert(g.id, g);
        }
        if done {
            completed = true;
            break;
        }
    }

    let (next_day, next_covered_until, next_resume) = if completed {
        (target_day, old.covered_until.max(target_day), None)
    } else {
        (
            old.day,
            old.covered_until,
            Some(RefreshResume {
                next_page: start_page + MAX_NEWEST_PAGES_PER_RUN,
                since,
                target_day,
            }),
        )
    };

    let mut games: Vec<Fresh> = games.into_values().collect();
    games.sort_by_key(|g| g.id);
    Ok(Some(Overlay {
        day: next_day,
        covered_until: next_covered_until,
        resume: next_resume,
        popular: order,
        games,
    }))
}

/// 500 games of the store: sort 10 = most popular, 40 = newest.
async fn store_page(sort: u32, start: u32) -> Result<Vec<Fresh>> {
    let query = serde_json::json!({
        "query": { "start": start, "count": 500, "sort": sort, "filters": { "released_only": true, "type_filters": { "include_games": true } } },
        "context": { "language": "english", "country_code": "US" },
        "data_request": { "include_release": true, "include_tag_count": 20, "include_basic_info": true, "include_reviews": true, "include_supported_languages": true }
    });
    let json = super::catalog::get("https://api.steampowered.com/IStoreQueryService/Query/v1/", &[("input_json", &query.to_string())]).await?;
    Ok(json["response"]["store_items"].as_array().into_iter().flatten().filter_map(parse_store_item).collect())
}

/// What only the store knows of the games on screen: art, price and the short gameplay loop.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoreCard {
    pub app_id: u32,
    pub image: Option<String>,
    pub cover: Option<String>,
    pub hero: Option<String>,
    pub price: Option<String>,
    pub discount: u32,
    /// A few seconds of gameplay, no sound.
    pub clip: Option<String>,
}

fn parse_card(item: &Value) -> Option<StoreCard> {
    const ART: &str = "https://shared.fastly.steamstatic.com/store_item_assets/";
    const VIDEO: &str = "https://video.fastly.steamstatic.com/store_trailers/";
    let app_id = u32::try_from(item["id"].as_u64()?).ok()?;
    let format = item["assets"]["asset_url_format"].as_str().filter(|f| f.starts_with("steam/apps/"));
    let art = |k: &str| Some(format!("{ART}{}", format?.replace("${FILENAME}", item["assets"][k].as_str()?)));
    let offer = &item["best_purchase_option"];
    let clip = ["highlights", "other_trailers"]
        .iter()
        .flat_map(|k| item["trailers"][k].as_array().into_iter().flatten())
        .flat_map(|t| t["microtrailer"].as_array().into_iter().flatten())
        .filter(|m| m["type"].as_str() == Some("video/webm"))
        .find_map(|m| m["filename"].as_str())
        .map(|f| format!("{VIDEO}{f}"));
    Some(StoreCard {
        app_id,
        image: art("header"),
        cover: art("library_capsule_2x").or_else(|| art("library_capsule")),
        hero: art("library_hero_2x").or_else(|| art("library_hero")),
        price: offer["formatted_final_price"].as_str().map(str::to_string),
        discount: offer["discount_pct"].as_u64().unwrap_or(0) as u32,
        clip,
    })
}

pub async fn store_cards(app_ids: &[u32], locale: &str) -> Result<Vec<StoreCard>> {
    type Cache = Mutex<HashMap<(u32, bool), (Instant, StoreCard)>>;
    static CACHE: OnceLock<Cache> = OnceLock::new();
    let cache = CACHE.get_or_init(Mutex::default);
    let english = crate::i18n::is_english(locale);
    let (mut out, mut missing) = (Vec::new(), Vec::new());
    {
        let kept = lock(cache);
        for id in app_ids.iter().take(MAX_PAGE) {
            match kept.get(&(*id, english)) {
                Some((at, card)) if at.elapsed() < STORE_CARD_TTL => out.push(card.clone()),
                _ => missing.push(*id),
            }
        }
    }
    if !missing.is_empty() {
        let query = serde_json::json!({
            "ids": missing.iter().map(|id| serde_json::json!({ "appid": id })).collect::<Vec<_>>(),
            "context": { "language": super::catalog::steam_store_lang(locale), "country_code": "BR" },
            "data_request": { "include_assets": true, "include_trailers": true }
        });
        let json = super::catalog::get("https://api.steampowered.com/IStoreBrowseService/GetItems/v1/", &[("input_json", &query.to_string())]).await?;
        let new: Vec<StoreCard> = json["response"]["store_items"].as_array().into_iter().flatten().filter_map(parse_card).collect();
        let mut kept = lock(cache);
        if kept.len() > 5_000 {
            kept.clear();
        }
        let now = Instant::now();
        for card in &new {
            kept.insert((card.app_id, english), (now, card.clone()));
        }
        out.extend(new);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> Index {
        let raw = json!({
            "day": 20_000,
            "tags": [[122, "RPG", "RPG"], [1667, "Horror", "Terror"], [4166, "Atmospheric", "Atmosférico"]],
            "names": ["Estúdio A", "Estúdio B"],
            "platforms": [["n64", "Nintendo 64", "Nintendo", "Nintendo - Nintendo 64"], ["ps2", "PlayStation 2", "Sony", "Sony - PlayStation 2"]],
            "pc": {
                "id": [10, 20, 30, 40], "day": [18_300, 18_800, 19_800, 10], "reviews": [9000, 500, 3, 0], "score": [95, 99, 100, 0],
                "title": ["Pokémon Fã", "Nave Livre", "Livre Nave 2", "Antigo"],
                "tags": [[0, 2], [0, 1], [1, 2], []], "dev": [[0], [1], [0, 1], []], "pub": [[0], [0], [1], []],
                "couch": [0, 1, 4, 3], "flags": [1 | 128, 8 | 32, 64, 1]
            },
            "consoles": {
                "platform": [0, 1], "year": [1998, 2004], "cover": ["Corrida & Cia (USA)", ""], "title": ["Corrida & Cia", "Outro"],
                "tags": [[], [0]], "dev": [[0], []], "pub": [[], []], "couch": [4, 0], "flags": [0, 1]
            }
        });
        Index::new(serde_json::from_value(raw).unwrap(), None).unwrap()
    }

    fn titles(f: Filters) -> Vec<String> {
        sample().find(&f, "pt-BR", &[]).items.into_iter().map(|c| c.title).collect()
    }

    #[test]
    fn each_filter_narrows_and_the_order_changes() {
        assert_eq!(titles(Filters::default()), ["Pokémon Fã", "Nave Livre", "Livre Nave 2", "Antigo"]);
        assert_eq!(titles(Filters { text: "nave".into(), ..Default::default() }), ["Nave Livre", "Livre Nave 2"], "a title that starts with it wins");
        assert_eq!(titles(Filters { text: "pokemon".into(), ..Default::default() }), ["Pokémon Fã"]);
        assert_eq!(titles(Filters { genres: vec![122, 1667], ..Default::default() }), ["Nave Livre"], "all the genres");
        assert_eq!(titles(Filters { tags: vec![999], ..Default::default() }).len(), 0, "an unknown tag is not ignored");
        assert_eq!(titles(Filters { developers: vec!["Estúdio B".into()], ..Default::default() }), ["Nave Livre", "Livre Nave 2"]);
        assert_eq!(titles(Filters { features: vec!["ptBr".into()], ..Default::default() }), ["Pokémon Fã"]);
        assert_eq!(titles(Filters { year_from: Some(2021), year_to: Some(2024), ..Default::default() }), ["Nave Livre", "Livre Nave 2"]);
        assert_eq!(titles(Filters { sort: Sort::Newest, ..Default::default() })[0], "Livre Nave 2");
        assert_eq!(titles(Filters { sort: Sort::BestRated, ..Default::default() }), ["Nave Livre", "Pokémon Fã", "Livre Nave 2", "Antigo"], "few reviews do not win");
        assert_eq!(titles(Filters { page: 1, page_size: Some(3), ..Default::default() }), ["Antigo"]);
    }

    #[test]
    fn couch_games_by_number_of_players() {
        let players = |n| titles(Filters { players: n, ..Default::default() });
        assert_eq!(players(2), ["Nave Livre", "Livre Nave 2", "Antigo"], "local without a number counts for two");
        assert_eq!(players(3), ["Livre Nave 2", "Antigo"]);
        assert_eq!(players(4), ["Livre Nave 2"]);
        let found = sample().find(&Filters { players: 4, ..Default::default() }, "en", &[]);
        assert_eq!(found.facets.players, [3, 2, 1], "the other options keep their counts");
        assert_eq!((players_in_text("A party game for 2-8 players!"), players_in_text("Up to four friends"), players_in_text("Level 99")), (8, 4, 0));
    }

    #[test]
    fn the_panel_counts_what_each_option_would_bring() {
        let f = Filters { developers: vec!["Estúdio A".into()], year_from: Some(2023), ..Default::default() };
        let found = sample().find(&f, "pt-BR", &[]);
        assert_eq!(found.total, 1);
        assert_eq!(found.facets.developers.iter().map(|d| (d.name.as_str(), d.count)).collect::<Vec<_>>(), [("Estúdio A", 1), ("Estúdio B", 1)]);
        assert_eq!(found.facets.years.len(), 2, "every year of the studio");
        assert_eq!(found.facets.genres, [Count { id: 1667, name: "Terror".into(), count: 1 }]);
        assert_eq!(found.facets.tags[0].name, "Atmosférico");
    }

    #[test]
    fn console_games_have_platforms_and_covers() {
        let f = Filters { mode: Mode::Consoles, platforms: vec!["n64".into()], ..Default::default() };
        let found = sample().find(&f, "en", &[]);
        assert_eq!(found.items[0].key, "n64:corrida & cia".replace('&', "").replace("  ", " "));
        assert_eq!(found.items[0].image.as_deref(), Some("https://thumbnails.libretro.com/Nintendo%20-%20Nintendo%2064/Named_Boxarts/Corrida%20%26%20Cia%20(USA).png"));
        assert_eq!(found.facets.platforms.iter().map(|p| p.count).collect::<Vec<_>>(), [1, 1]);
    }

    #[test]
    fn sources_say_what_can_be_downloaded() {
        let dir = std::env::temp_dir().join(format!("friendo-cat-{}", uuid::Uuid::new_v4()));
        let catalog = Catalog::new(&dir);
        let feed = br#"{"name":"Livres","downloads":[{"title":"Nave Livre v1.0","uris":["https://example.org/n.zip"],"uploadDate":"2026-01-01","fileSize":"1 MB"}]}"#;
        let loaded = Arc::new(crate::downloads::source::Loaded::new(crate::downloads::source::parse(feed).unwrap()));
        let index = sample();
        let presence = catalog.presence(&index, Mode::Pc, vec![("s1".into(), "Livres".into(), 1, loaded)]);
        let found = index.find(&Filters { sources: vec!["s1".into()], ..Default::default() }, "pt-BR", &presence);
        assert_eq!((found.total, found.items[0].title.as_str(), found.items[0].sources.as_slice()), (1, "Nave Livre", &["Livres".to_string()][..]));
        assert_eq!(found.facets.sources[0].count, 1);
    }

    #[test]
    fn reads_the_store_and_puts_it_on_top() {
        let item = json!({
            "id": 50, "success": 1, "name": " Novo ", "is_free": true, "tagids": [122, 4840], "content_descriptorids": [2],
            "release": { "steam_release_date": 1_750_000_000 }, "categories": { "supported_player_categoryids": [2, 39] },
            "reviews": { "summary_filtered": { "review_count": 700, "percent_positive": 88 } },
            "basic_info": { "short_description": "Up to 4 players", "developers": [{ "name": "Estúdio C" }] },
            "supported_languages": [{ "elanguage": 22, "full_audio": true }]
        });
        let fresh = parse_store_item(&item).unwrap();
        assert_eq!((fresh.title.as_str(), fresh.couch, fresh.flags), ("Novo", 4, SINGLE | COOP_LOCAL | FREE | PT_BR | PT_BR_AUDIO));
        let mut adult = item.clone();
        adult["content_descriptorids"] = json!([3]);
        assert_eq!(parse_store_item(&adult), None);
        let mut soon = item;
        soon["release"]["is_coming_soon"] = json!(true);
        assert_eq!(parse_store_item(&soon), None);

        let Index { built, tags, mut names, pc: Table { mut games, .. }, .. } = sample();
        let mut fresh = fresh;
        fresh.fetched_day = built + 1;
        merge(&mut games, Overlay { day: built + 1, covered_until: built + 1, resume: None, popular: vec![30], games: vec![fresh] }, built, &tags, &mut names);
        assert_eq!(games.iter().map(|g| g.app_id).collect::<Vec<_>>(), [30, 10, 50, 20, 40][..].iter().copied().collect::<Vec<u32>>());
        assert_eq!(names.last().map(String::as_str), Some("Estúdio C"));
    }

    #[test]
    fn stale_overlay_entry_does_not_overwrite_newer_embedded_index_metadata() {
        let Index { built, tags, mut names, pc: Table { mut games, .. }, .. } = sample();
        let stale_existing = Fresh {
            id: 10,
            title: "Título Antigo do Overlay".into(),
            day: 18_300,
            fetched_day: built - 10,
            reviews: 12,
            score: 40,
            tags: vec![],
            dev: vec![],
            publisher: vec![],
            couch: 0,
            flags: 0,
        };
        let legacy_stale_existing = Fresh {
            id: 20,
            title: "Legado Sem FetchedDay".into(),
            day: 18_800,
            fetched_day: 0, // falls back to overlay.day (built - 5) < built
            reviews: 1,
            score: 10,
            tags: vec![],
            dev: vec![],
            publisher: vec![],
            couch: 0,
            flags: 0,
        };
        let fresher_existing = Fresh {
            id: 30,
            title: "Livre Nave 2 Atualizado".into(),
            day: 19_800,
            fetched_day: built + 2,
            reviews: 1200,
            score: 98,
            tags: vec![122],
            dev: vec!["Estúdio A".into()],
            publisher: vec![],
            couch: 4,
            flags: FREE,
        };
        let missing_from_embedded = Fresh {
            id: 99,
            title: "Jogo Novo Ausente".into(),
            day: 19_900,
            fetched_day: built - 1,
            reviews: 50,
            score: 90,
            tags: vec![],
            dev: vec![],
            publisher: vec![],
            couch: 0,
            flags: SINGLE,
        };

        let overlay = Overlay {
            day: built - 5,
            covered_until: built - 5,
            resume: None,
            popular: vec![40], // stale popularity must not reorder newer embedded index
            games: vec![stale_existing, legacy_stale_existing, fresher_existing, missing_from_embedded],
        };
        merge(&mut games, overlay, built, &tags, &mut names);

        let by_id = |id: u32| games.iter().find(|g| g.app_id == id).unwrap();
        // Existing games with older overlay fetched_day keep embedded metadata intact.
        assert_eq!(by_id(10).title, "Pokémon Fã");
        assert_eq!(by_id(10).reviews, 9000);
        assert_eq!(by_id(20).title, "Nave Livre");
        assert_eq!(by_id(20).reviews, 500);
        // Existing game with fetched_day >= built IS updated.
        assert_eq!(by_id(30).title, "Livre Nave 2 Atualizado");
        assert_eq!(by_id(30).reviews, 1200);
        // Brand-new game absent from embedded index is still appended.
        assert_eq!(by_id(99).title, "Jogo Novo Ausente");
        // Stale overlay.popular did not push app 40 ahead of app 10.
        assert_eq!(games[0].app_id, 10);
    }

    #[tokio::test]
    async fn refresh_saves_resume_after_12_pages_and_completes_gap_without_advancing_since_prematurely() {
        let built = 20_000;
        let now_day = 20_100;
        let make_fresh = |id: u32, day: i64| Fresh {
            id,
            title: format!("Game {id}"),
            day,
            fetched_day: 0,
            reviews: 10,
            score: 80,
            tags: vec![],
            dev: vec![],
            publisher: vec![],
            couch: 0,
            flags: SINGLE,
        };

        // Simulate 15 pages of newest releases: pages 0..14 span days 20_100 down to 19_990.
        // Page 11 only reaches day 20_040 (> since = 19_993), so Run 1 hits the 12-page cap!
        let fake_store = |sort: u32, start: u32| {
            let items = if sort == 10 {
                vec![make_fresh(1, now_day)]
            } else {
                let page = start / 500;
                if page < 14 {
                    // Page 0 -> day 20_100, ..., Page 11 -> 20_045, Page 12 -> 20_010, Page 13 -> 19_990 (< 19_993)
                    let day = match page {
                        0..=11 => now_day - i64::from(page) * 5,
                        12 => 20_010,
                        _ => 19_990,
                    };
                    vec![make_fresh(1000 + page, day)]
                } else {
                    vec![]
                }
            };
            async move { Ok(items) }
        };

        // Run 1: stops at 12-page cap; must NOT advance covered_until or day, and must store resume at page 12.
        let mut seen_starts_1 = Vec::new();
        let ov1 = compute_refresh_overlay(Overlay::default(), built, now_day, |sort, start| {
            if sort == 40 {
                seen_starts_1.push(start);
            }
            fake_store(sort, start)
        })
        .await
        .unwrap()
        .expect("run 1 should produce partial overlay");
        assert_eq!(seen_starts_1.len(), 12);
        assert_eq!(seen_starts_1[0], 0);
        assert_eq!(seen_starts_1[11], 11 * 500);
        assert_eq!(ov1.covered_until, 0, "must not advance covered_until while gap remains");
        assert_eq!(ov1.day, 0, "must not mark day complete while resume is pending");
        assert_eq!(
            ov1.resume,
            Some(RefreshResume {
                next_page: 12,
                since: built - 7,
                target_day: now_day,
            })
        );
        assert!(ov1.games.iter().all(|g| g.fetched_day == now_day));

        // Run 2: resumes from page 12 (not page 0, and not using max(g.day) == 20_100 as since!),
        // reads gap pages 12 and 13, clears resume, and advances covered_until to target_day.
        let mut seen_starts_2 = Vec::new();
        let ov2 = compute_refresh_overlay(ov1, built, now_day, |sort, start| {
            if sort == 40 {
                seen_starts_2.push(start);
            }
            fake_store(sort, start)
        })
        .await
        .unwrap()
        .expect("run 2 should complete remaining gap");
        assert_eq!(seen_starts_2, vec![12 * 500, 13 * 500]);
        assert_eq!(ov2.resume, None);
        assert_eq!(ov2.covered_until, now_day);
        assert_eq!(ov2.day, now_day);
        // Every page 0..=13 (including the previously unread gap 12 & 13) is present!
        for p in 0..=13u32 {
            assert!(
                ov2.games.iter().any(|g| g.id == 1000 + p),
                "missing game from page {p}"
            );
        }

        // Run 3 on the same day with resume cleared -> skips cleanly (returns None).
        let ov3 = compute_refresh_overlay(ov2, built, now_day, |_, _| async {
            panic!("should not fetch once covered for today")
        })
        .await
        .unwrap();
        assert!(ov3.is_none());
    }

    #[test]
    fn reads_the_art_and_the_clip_of_a_card() {
        let card = parse_card(&json!({
            "id": 10,
            "assets": { "asset_url_format": "steam/apps/10/${FILENAME}?t=1", "header": "abc/header.jpg", "library_hero": "hero.jpg" },
            "best_purchase_option": { "formatted_final_price": "R$ 10,00", "discount_pct": 50 },
            "trailers": { "highlights": [{ "microtrailer": [{ "filename": "10/a.mp4", "type": "video/mp4" }, { "filename": "10/a.webm", "type": "video/webm" }] }] }
        }))
        .unwrap();
        assert_eq!(card.image.as_deref(), Some("https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/10/abc/header.jpg?t=1"));
        assert_eq!((card.cover, card.discount), (None, 50));
        assert_eq!(card.clip.as_deref(), Some("https://video.fastly.steamstatic.com/store_trailers/10/a.webm"));
    }

    #[test]
    fn the_index_of_the_app_opens() {
        let index = Index::read(None).unwrap();
        let started = std::time::Instant::now();
        let found = index.find(&Filters { players: 4, ..Default::default() }, "pt-BR", &[]);
        println!("{} games, 4 players: {} in {:?}", index.pc.games.len(), found.total, started.elapsed());
        assert!(index.pc.games.len() > 80_000 && found.total > 1_000 && !index.tags.is_empty());
        let consoles = index.find(&Filters { mode: Mode::Consoles, ..Default::default() }, "pt-BR", &[]);
        assert!(consoles.total > 8_000 && consoles.facets.platforms.iter().all(|p| p.count > 0), "{:?}", consoles.facets.platforms);
    }
}
