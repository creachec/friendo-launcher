//! Catalogue of games to discover: Steam's public store lists and search, no key needed.
//! It says what exists. It has no downloads: those only come from the user's own sources.
use anyhow::{bail, Result};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const UA: &str = "FriendoLauncher/1.0 (personal game launcher; catalogue)";
const FRESH: Duration = Duration::from_secs(30 * 60);
const SHELVES_PT: [(&str, &str); 4] = [
    ("top_sellers", "Mais vendidos"),
    ("new_releases", "Lançamentos"),
    ("specials", "Em promoção"),
    ("coming_soon", "Em breve"),
];
const SHELVES_EN: [(&str, &str); 4] = [
    ("top_sellers", "Top sellers"),
    ("new_releases", "New releases"),
    ("specials", "Specials"),
    ("coming_soon", "Coming soon"),
];

pub fn steam_store_lang(locale: &str) -> &'static str {
    if crate::i18n::is_english(locale) {
        "english"
    } else {
        "brazilian"
    }
}

fn free_label(locale: &str) -> &'static str {
    if crate::i18n::is_english(locale) {
        "Free"
    } else {
        "Grátis"
    }
}

fn shelves_for_locale(locale: &str) -> &'static [(&'static str, &'static str); 4] {
    if crate::i18n::is_english(locale) {
        &SHELVES_EN
    } else {
        &SHELVES_PT
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogGame {
    pub app_id: u32,
    pub title: String,
    pub image: String,
    pub price: Option<String>,
    pub discount: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shelf {
    pub id: String,
    pub title: String,
    pub games: Vec<CatalogGame>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogDetails {
    pub app_id: u32,
    pub title: String,
    pub description: String,
    pub hero: Option<String>,
    pub genres: Vec<String>,
    pub developer: Option<String>,
    pub release: Option<String>,
    pub price: Option<String>,
    pub score: Option<u64>,
    pub screenshots: Vec<String>,
}

fn image(app_id: u32) -> String {
    format!("https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{app_id}/header.jpg")
}

/// Cents to "R$ 59,90".
fn price(cents: Option<u64>, currency: Option<&str>, locale: &str) -> Option<String> {
    let cents = cents?;
    if cents == 0 {
        return Some(free_label(locale).into());
    }
    let amount = format!("{},{:02}", cents / 100, cents % 100);
    Some(match currency {
        Some("BRL") | None => format!("R$ {amount}"),
        Some(other) => format!("{other} {amount}"),
    })
}

/// Text of the store: entities decoded, no markup.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for c in text.chars() {
        match c {
            '<' => tag = true,
            '>' if tag => {
                tag = false;
                out.push(' ');
            }
            _ if tag => {}
            c => out.push(c),
        }
    }
    let out = out.replace("&quot;", "\"").replace("&#39;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&nbsp;", " ").replace("&amp;", "&");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn picture(value: &Value) -> Option<String> {
    value.as_str().filter(|u| u.starts_with("https://")).map(str::to_string)
}

fn push(games: &mut Vec<CatalogGame>, game: Option<CatalogGame>) {
    if let Some(g) = game.filter(|g| !g.title.is_empty() && !games.iter().any(|k| k.app_id == g.app_id)) {
        games.push(g);
    }
}

pub fn parse_shelves(json: &Value) -> Vec<Shelf> {
    parse_shelves_for_locale(json, crate::i18n::LOCALE_PT_BR)
}

pub fn parse_shelves_for_locale(json: &Value, locale: &str) -> Vec<Shelf> {
    shelves_for_locale(locale)
        .iter()
        .filter_map(|(id, title)| {
            let mut games = Vec::new();
            for item in json[*id]["items"].as_array().into_iter().flatten() {
                // type 0 is a single game; the others are packages and bundles.
                if item["type"].as_u64().unwrap_or(0) != 0 {
                    continue;
                }
                let app_id = item["id"].as_u64().and_then(|n| u32::try_from(n).ok());
                push(&mut games, app_id.map(|app_id| CatalogGame {
                    app_id,
                    title: plain(item["name"].as_str().unwrap_or("")),
                    image: picture(&item["header_image"]).unwrap_or_else(|| image(app_id)),
                    // "Coming soon" comes with a zero that is not "free".
                    price: price(item["final_price"].as_u64().filter(|p| *p > 0), item["currency"].as_str(), locale),
                    discount: item["discount_percent"].as_u64().unwrap_or(0) as u32,
                }));
            }
            (!games.is_empty()).then(|| Shelf { id: id.to_string(), title: title.to_string(), games })
        })
        .collect()
}

pub fn parse_search(json: &Value) -> Vec<CatalogGame> {
    parse_search_for_locale(json, crate::i18n::LOCALE_PT_BR)
}

pub fn parse_search_for_locale(json: &Value, locale: &str) -> Vec<CatalogGame> {
    let mut games = Vec::new();
    for item in json["items"].as_array().into_iter().flatten().filter(|i| i["type"].as_str().is_none_or(|t| t == "app")) {
        let app_id = item["id"].as_u64().and_then(|n| u32::try_from(n).ok());
        push(&mut games, app_id.map(|app_id| CatalogGame {
            app_id,
            title: plain(item["name"].as_str().unwrap_or("")),
            image: image(app_id),
            price: price(item["price"]["final"].as_u64(), item["price"]["currency"].as_str(), locale),
            discount: 0,
        }));
    }
    games
}

pub fn parse_details(app_id: u32, json: &Value) -> Option<CatalogDetails> {
    parse_details_for_locale(app_id, json, crate::i18n::LOCALE_PT_BR)
}

pub fn parse_details_for_locale(app_id: u32, json: &Value, locale: &str) -> Option<CatalogDetails> {
    let entry = &json[app_id.to_string()];
    if entry["success"].as_bool() != Some(true) {
        return None;
    }
    let d = &entry["data"];
    let first = |v: &Value| v.as_array().and_then(|a| a.first()).and_then(Value::as_str).map(str::to_string);
    let text = |v: &Value| v.as_str().map(plain).filter(|t| !t.is_empty());
    Some(CatalogDetails {
        app_id,
        title: text(&d["name"])?,
        description: text(&d["short_description"]).unwrap_or_default(),
        hero: picture(&d["background_raw"]).or_else(|| picture(&d["header_image"])),
        genres: d["genres"].as_array().into_iter().flatten().filter_map(|g| text(&g["description"])).take(4).collect(),
        developer: first(&d["developers"]),
        release: text(&d["release_date"]["date"]),
        price: if d["is_free"].as_bool() == Some(true) { Some(free_label(locale).into()) } else { text(&d["price_overview"]["final_formatted"]) },
        score: d["metacritic"]["score"].as_u64(),
        screenshots: d["screenshots"].as_array().into_iter().flatten().filter_map(|s| picture(&s["path_full"])).take(12).collect(),
    })
}

pub(super) async fn get(url: &str, query: &[(&str, &str)]) -> Result<Value> {
    let http = reqwest::Client::builder().user_agent(UA).timeout(Duration::from_secs(20)).build()?;
    let resp = http.get(url).query(query).send().await?;
    if resp.status().as_u16() == 429 {
        bail!("{}", crate::i18n::msg("err.catalog.rate_limited"));
    }
    Ok(resp.error_for_status()?.json().await?)
}

type ShelvesCache = Mutex<HashMap<String, (Instant, Vec<Shelf>)>>;

fn shelves_cache() -> &'static ShelvesCache {
    static CACHE: OnceLock<ShelvesCache> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cache_key(locale: &str) -> String {
    if crate::i18n::is_english(locale) {
        crate::i18n::LOCALE_EN.to_string()
    } else {
        crate::i18n::LOCALE_PT_BR.to_string()
    }
}

pub async fn shelves(locale: &str) -> Result<Vec<Shelf>> {
    let key = cache_key(locale);
    if let Some((at, shelves)) = shelves_cache().lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        if at.elapsed() < FRESH {
            return Ok(shelves.clone());
        }
    }
    let lang = steam_store_lang(&key);
    let json = get("https://store.steampowered.com/api/featuredcategories/", &[("l", lang), ("cc", "BR")]).await?;
    let shelves = parse_shelves_for_locale(&json, &key);
    if shelves.is_empty() {
        bail!("{}", crate::i18n::msg("err.catalog.empty"));
    }
    shelves_cache().lock().unwrap_or_else(|e| e.into_inner()).insert(key, (Instant::now(), shelves.clone()));
    Ok(shelves)
}

pub async fn search(text: &str, locale: &str) -> Result<Vec<CatalogGame>> {
    let key = cache_key(locale);
    let lang = steam_store_lang(&key);
    Ok(parse_search_for_locale(&get("https://store.steampowered.com/api/storesearch/", &[("term", text), ("l", lang), ("cc", "BR")]).await?, &key))
}

pub async fn details(app_id: u32, locale: &str) -> Result<Option<CatalogDetails>> {
    let key = cache_key(locale);
    let lang = steam_store_lang(&key);
    let id = app_id.to_string();
    Ok(parse_details_for_locale(app_id, &get("https://store.steampowered.com/api/appdetails", &[("appids", &id), ("l", lang), ("cc", "BR")]).await?, &key))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_the_store_lists() {
        let shelves = parse_shelves(&json!({
            "0": { "id": "cat_spotlight" },
            "top_sellers": { "items": [
                { "id": 10, "type": 0, "name": "Nave &amp; Cia", "final_price": 5990, "currency": "BRL", "discount_percent": 20, "header_image": "https://example.org/a.jpg" },
                { "id": 10, "type": 0, "name": "Nave &amp; Cia" },
                { "id": 99, "type": 1, "name": "Pacote" },
                { "id": 11, "type": 0, "name": "" }
            ] },
            "coming_soon": { "items": [{ "id": 12, "type": 0, "name": "Futuro", "final_price": 0, "header_image": "http://sem-https" }] },
            "specials": { "items": [] }
        }));
        assert_eq!(shelves.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), ["Mais vendidos", "Em breve"]);
        assert_eq!(shelves[0].games, [CatalogGame { app_id: 10, title: "Nave & Cia".into(), image: "https://example.org/a.jpg".into(), price: Some("R$ 59,90".into()), discount: 20 }]);
        assert_eq!(shelves[1].games[0].price, None);
        assert!(shelves[1].games[0].image.contains("/12/header.jpg"));
    }

    #[test]
    fn reads_search_and_details() {
        let found = parse_search(&json!({ "total": 2, "items": [
            { "type": "app", "id": 20, "name": "Livre", "price": { "currency": "BRL", "initial": 100, "final": 5 } },
            { "type": "sub", "id": 21, "name": "Pacote" }, { "type": "app", "id": 22, "name": "Sem preço" }
        ] }));
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].price.as_deref(), found[1].price.as_deref()), (Some("R$ 0,05"), None));
        let d = parse_details(20, &json!({ "20": { "success": true, "data": {
            "name": "Livre", "short_description": "Um <b>jogo</b> &quot;bom&quot;", "is_free": true, "developers": ["Estúdio"],
            "genres": [{ "id": "1", "description": "Ação" }], "release_date": { "date": "1 jan. 2026" },
            "screenshots": [{ "path_full": "https://example.org/1.jpg" }, { "path_full": "javascript:x" }]
        } } })).unwrap();
        assert_eq!((d.description.as_str(), d.price.as_deref(), d.screenshots.len()), ("Um jogo \"bom\"", Some("Grátis"), 1));
        assert!(parse_details(5, &json!({ "5": { "success": false } })).is_none());
    }

    #[test]
    fn english_locale_uses_english_labels_and_separate_cache_key() {
        assert_eq!(steam_store_lang("pt-BR"), "brazilian");
        assert_eq!(steam_store_lang("en"), "english");
        assert_ne!(cache_key("pt-BR"), cache_key("en"));

        let sample = json!({
            "top_sellers": { "items": [{ "id": 10, "type": 0, "name": "Test Game", "final_price": 5990, "currency": "BRL", "discount_percent": 0 }] }
        });
        let pt = parse_shelves_for_locale(&sample, "pt-BR");
        let en = parse_shelves_for_locale(&sample, "en");
        assert_eq!(pt[0].title, "Mais vendidos");
        assert_eq!(en[0].title, "Top sellers");

        let free_details = json!({ "20": { "success": true, "data": { "name": "Freebie", "is_free": true } } });
        assert_eq!(parse_details_for_locale(20, &free_details, "pt-BR").unwrap().price.as_deref(), Some("Grátis"));
        assert_eq!(parse_details_for_locale(20, &free_details, "en").unwrap().price.as_deref(), Some("Free"));
    }
}
