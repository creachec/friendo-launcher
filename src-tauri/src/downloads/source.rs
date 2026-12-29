//! Download sources: the JSON that Hydra-compatible sources publish,
//! `{ "name", "downloads": [{ "title", "uris", "uploadDate", "fileSize", ... }] }`.
//! Own reader for that format; no code from Hydra. The user adds every source: the
//! launcher ships with none and suggests none.
use super::{link, matcher};
use anyhow::{anyhow, bail, Result};
use chrono::{DateTime, NaiveDate, NaiveDateTime};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub const MAX_FEED_BYTES: usize = 64 << 20;
const MAX_ENTRIES: usize = 200_000;
const MAX_LINKS: usize = 32;
const MAX_PARTS: usize = 500;
const MAX_TEXT: usize = 255;

/// One way to get a download: a link, or all the parts of a split archive.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mirror {
    pub uris: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub title: String,
    pub file_size: String,
    /// Milliseconds; 0 when the source has no readable date.
    pub uploaded_at: i64,
    pub mirrors: Vec<Mirror>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    /// A console such as `ps2`; PC when missing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    /// The Steam app the source says it is for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steam_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Feed {
    pub name: String,
    pub entries: Vec<Entry>,
}

fn text(value: Option<&Value>) -> Option<String> {
    let t: String = value?.as_str()?.chars().filter(|c| !c.is_control()).collect();
    let t = t.trim();
    (!t.is_empty()).then(|| t.chars().take(MAX_TEXT).collect())
}

fn links(value: Option<&Value>, max: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for uri in value.and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
        let uri = uri.trim();
        if out.len() < max && link::classify(uri).is_some() && !out.iter().any(|u| u == uri) {
            out.push(uri.to_string());
        }
    }
    out
}

fn entry(value: &Value) -> Option<Entry> {
    let title = text(value.get("title"))?;
    let mut mirrors: Vec<Mirror> = Vec::new();
    let mut rejected_group_uris: HashSet<String> = HashSet::new();
    for group in value.get("uriGroups").and_then(Value::as_array).into_iter().flatten().take(MAX_LINKS) {
        let Some(parts) = group.as_array() else { continue };
        let uris = links(Some(group), MAX_PARTS);
        // A split archive with a missing part is useless.
        if uris.len() > 1 && uris.len() == parts.len() {
            mirrors.push(Mirror { uris });
        } else if parts.len() > 1 {
            rejected_group_uris.extend(uris);
        }
    }
    for uri in links(value.get("uris"), MAX_LINKS) {
        if !rejected_group_uris.contains(&uri) && !mirrors.iter().any(|m| m.uris.contains(&uri)) {
            mirrors.push(Mirror { uris: vec![uri] });
        }
    }
    if mirrors.is_empty() {
        return None;
    }
    let steam_id = (value.get("shop").and_then(Value::as_str) == Some("steam"))
        .then(|| text(value.get("objectId")))
        .flatten()
        .filter(|id| id.bytes().all(|b| b.is_ascii_digit()));
    Some(Entry {
        title,
        file_size: text(value.get("fileSize")).unwrap_or_default(),
        uploaded_at: value.get("uploadDate").and_then(Value::as_str).and_then(date_ms).unwrap_or(0),
        mirrors,
        password: value.get("filePassword").and_then(Value::as_str).filter(|p| !p.is_empty() && p.len() <= MAX_TEXT).map(str::to_string),
        platform: text(value.get("platform")).map(|p| p.to_lowercase()).filter(|p| p != "pc" && p != "windows"),
        steam_id,
    })
}

/// Reads a source. A broken download is skipped; a file that is not a source is an error.
pub fn parse(bytes: &[u8]) -> Result<Feed> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let json: Value = serde_json::from_slice(bytes)
        .map_err(|_| anyhow!(crate::i18n::msg("err.downloads.source_invalid_json")))?;
    let name = text(json.get("name"))
        .ok_or_else(|| anyhow!(crate::i18n::msg("err.downloads.source_no_name")))?;
    let list = json
        .get("downloads")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!(crate::i18n::msg("err.downloads.source_no_list")))?;
    let entries: Vec<Entry> = list.iter().take(MAX_ENTRIES).filter_map(entry).collect();
    if entries.is_empty() && !list.is_empty() {
        bail!("{}", crate::i18n::msg("err.downloads.source_no_readable_items"));
    }
    Ok(Feed { name, entries })
}

/// The upload date in the forms sources use; without a time zone it counts as UTC.
fn date_ms(raw: &str) -> Option<i64> {
    let raw = raw.trim();
    let ms = DateTime::parse_from_rfc3339(raw).or_else(|_| DateTime::parse_from_rfc2822(raw)).map(|d| d.timestamp_millis()).ok().or_else(|| {
        ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%d %H:%M", "%m/%d/%Y %H:%M:%S", "%m/%d/%Y, %I:%M:%S %p"]
            .iter()
            .find_map(|f| NaiveDateTime::parse_from_str(raw, f).ok())
            .or_else(|| {
                ["%Y-%m-%d", "%Y/%m/%d", "%m/%d/%Y", "%B %d, %Y", "%d %B %Y"]
                    .iter()
                    .find_map(|f| NaiveDate::parse_from_str(raw, f).ok())
                    .and_then(|d| d.and_hms_opt(0, 0, 0))
            })
            .map(|d| d.and_utc().timestamp_millis())
    })?;
    (ms > 0).then_some(ms)
}

/// The address a source is stored under, so that adding it twice in two ways is still one:
/// no fragment, no trailing slash, and a GitHub file page becomes the file itself.
pub fn normalize_url(raw: &str) -> Result<Url> {
    let mut url = link::web_url(raw)
        .ok_or_else(|| anyhow!(crate::i18n::msg("err.downloads.source_http_only")))?;
    url.set_fragment(None);
    if url.host_str() == Some("github.com") {
        let parts: Vec<String> = url.path().trim_matches('/').splitn(4, '/').map(str::to_string).collect();
        if let [owner, repo, kind, rest] = parts.as_slice() {
            if kind == "blob" || kind == "raw" {
                let path = format!("/{owner}/{repo}/{rest}");
                url.set_host(Some("raw.githubusercontent.com"))?;
                url.set_path(&path);
            }
        }
    }
    let path = url.path().trim_end_matches('/').to_string();
    url.set_path(&path);
    Ok(url)
}

/// A source in memory, with its titles ready to compare.
pub struct Loaded {
    pub feed: Feed,
    keys: Vec<matcher::ReleaseKey>,
    by_first_word: HashMap<String, Vec<u32>>,
    by_steam: HashMap<String, Vec<u32>>,
}

impl Loaded {
    pub fn new(feed: Feed) -> Self {
        let mut by_first_word: HashMap<String, Vec<u32>> = HashMap::new();
        let mut by_steam: HashMap<String, Vec<u32>> = HashMap::new();
        let mut keys = Vec::with_capacity(feed.entries.len());
        for (i, e) in feed.entries.iter().enumerate() {
            let key = matcher::ReleaseKey::new(&e.title);
            for word in key.first_words() {
                by_first_word.entry(word.to_string()).or_default().push(i as u32);
            }
            if let Some(id) = &e.steam_id {
                by_steam.entry(id.clone()).or_default().push(i as u32);
            }
            keys.push(key);
        }
        Self { feed, keys, by_first_word, by_steam }
    }

    /// The downloads of a game, the surest first, then the newest.
    pub fn for_game(&self, game: &matcher::GameKey) -> Vec<usize> {
        let mut found: Vec<(u8, usize)> = Vec::new();
        if let Some(id) = &game.steam_id {
            found.extend(self.by_steam.get(id).into_iter().flatten().map(|i| (3, *i as usize)));
        }
        let candidates = game.first_word().and_then(|w| self.by_first_word.get(w));
        for i in candidates.into_iter().flatten().map(|i| *i as usize) {
            let e = &self.feed.entries[i];
            // The source named another Steam game.
            let other = matches!((&e.steam_id, &game.steam_id), (Some(a), Some(b)) if a != b);
            if other || !game.same_platform(e.platform.as_deref()) || found.iter().any(|(_, f)| *f == i) {
                continue;
            }
            if let Some(score) = self.keys[i].score(game) {
                found.push((score, i));
            }
        }
        found.sort_by_key(|(score, i)| (std::cmp::Reverse(*score), std::cmp::Reverse(self.feed.entries[*i].uploaded_at)));
        found.into_iter().map(|(_, i)| i).collect()
    }

    /// Whether there is any download of a game, without listing them.
    pub fn has(&self, game: &matcher::GameKey) -> bool {
        if game.steam_id.as_ref().is_some_and(|id| self.by_steam.contains_key(id)) {
            return true;
        }
        let candidates = game.first_word().and_then(|w| self.by_first_word.get(w));
        candidates.into_iter().flatten().any(|i| {
            let e = &self.feed.entries[*i as usize];
            let other = matches!((&e.steam_id, &game.steam_id), (Some(a), Some(b)) if a != b);
            !other && game.same_platform(e.platform.as_deref()) && self.keys[*i as usize].score(game).is_some()
        })
    }

    /// Titles with every word of the search (the last one may be incomplete).
    pub fn search(&self, query: &matcher::Query) -> Vec<(u8, usize)> {
        self.keys.iter().enumerate().filter_map(|(i, k)| Some((k.search_score(query)?, i))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::downloads::matcher::{GameKey, Query};

    const MAGNET: &str = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=x";

    fn sample() -> Vec<u8> {
        serde_json::json!({
            "name": "Fonte de teste",
            "extra": 1,
            "downloads": [
                { "title": "Nave Livre v1.2 (+ 3 DLCs)", "uris": [MAGNET, "https://example.org/nave.zip", "file:///C:/x"], "uploadDate": "2026-01-02T03:04:05.000Z", "fileSize": "1.5 GB" },
                { "title": "Nave Livre 2", "uris": [MAGNET], "uploadDate": "2026-02-02", "fileSize": "2 GB" },
                { "title": "Partes", "uris": ["https://example.org/p1.zip", "https://example.org/q1.zip"], "uriGroups": [["https://example.org/p1.zip", "https://example.org/p2.zip"], ["https://example.org/q1.zip", "ftp://x"]], "uploadDate": "lixo", "fileSize": "", "filePassword": "abc" },
                { "title": "Outro nome", "uris": [MAGNET], "uploadDate": "", "fileSize": "1 MB", "shop": "steam", "objectId": "480" },
                { "title": "Nave Livre", "uris": [MAGNET], "uploadDate": "2020-01-01", "fileSize": "1 GB", "platform": "ps2" },
                { "title": "Sem link bom", "uris": ["javascript:alert(1)"] },
                { "uris": [MAGNET] },
                7
            ]
        }).to_string().into_bytes()
    }

    #[test]
    fn reads_the_format_and_skips_what_is_broken() {
        let mut bytes = b"\xef\xbb\xbf".to_vec();
        bytes.extend(sample());
        let feed = parse(&bytes).unwrap();
        assert_eq!(feed.name, "Fonte de teste");
        assert_eq!(feed.entries.len(), 5);
        assert_eq!(feed.entries[0].mirrors.len(), 2, "file:// is dropped");
        assert_eq!(feed.entries[0].uploaded_at, 1_767_323_045_000);
        assert_eq!(feed.entries[2].mirrors, vec![Mirror { uris: vec!["https://example.org/p1.zip".into(), "https://example.org/p2.zip".into()] }]);
        assert_eq!((feed.entries[2].uploaded_at, feed.entries[2].password.as_deref()), (0, Some("abc")));
        assert_eq!(feed.entries[3].steam_id.as_deref(), Some("480"));
    }

    #[test]
    fn a_page_that_is_not_a_source_is_an_error() {
        for bad in ["<html>", "[]", r#"{"downloads":[]}"#, r#"{"name":"x"}"#, r#"{"name":"x","downloads":[{"title":"a"}]}"#] {
            assert!(parse(bad.as_bytes()).is_err(), "{bad}");
        }
        assert!(parse(br#"{"name":"vazia","downloads":[]}"#).unwrap().entries.is_empty());
    }

    #[test]
    fn one_source_has_one_address() {
        let same = "https://raw.githubusercontent.com/o/r/main/a.json";
        for u in ["https://github.com/o/r/blob/main/a.json#L1", " https://github.com/o/r/raw/main/a.json/ ", same] {
            assert_eq!(normalize_url(u).unwrap().as_str(), same);
        }
        assert!(normalize_url("http://192.168.0.2/a.json").is_err());
        assert!(normalize_url("a.json").is_err());
    }

    #[test]
    fn finds_the_downloads_of_a_game() {
        let loaded = Loaded::new(parse(&sample()).unwrap());
        let titles = |k: GameKey| loaded.for_game(&k).into_iter().map(|i| loaded.feed.entries[i].title.clone()).collect::<Vec<_>>();
        assert_eq!(titles(GameKey::pc("Nave Livre™", None)), ["Nave Livre v1.2 (+ 3 DLCs)"]);
        assert_eq!(titles(GameKey::pc("Nave Livre 2", None)), ["Nave Livre 2"]);
        assert_eq!(titles(GameKey::pc("Spacewar", Some("480"))), ["Outro nome"]);
        assert_eq!(titles(GameKey::console("Nave Livre", "ps2")), ["Nave Livre"]);
        assert_eq!(loaded.search(&Query::new("livre nav")).len(), 3);
        assert_eq!(loaded.search(&Query::new("  ")).len(), 0);
    }
}
