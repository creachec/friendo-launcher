//! Catalogue of games to discover: Steam's public store lists and search, no key needed.
//! It says what exists. It has no downloads: those only come from the user's own sources.
use anyhow::{bail, Result};
use serde::Serialize;
use serde_json::Value;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const UA: &str = "FriendoLauncher/1.0 (personal game launcher; catalogue)";
const FRESH: Duration = Duration::from_secs(30 * 60);
const SHELVES: [(&str, &str); 4] = [("top_sellers", "Mais vendidos"), ("new_releases", "Lançamentos"), ("specials", "Em promoção"), ("coming_soon", "Em breve")];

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
fn price(cents: Option<u64>, currency: Option<&str>) -> Option<String> {
    let cents = cents?;
    if cents == 0 {
        return Some("Grátis".into());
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
    SHELVES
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
                    price: price(item["final_price"].as_u64().filter(|p| *p > 0), item["currency"].as_str()),
                    discount: item["discount_percent"].as_u64().unwrap_or(0) as u32,
                }));
            }
            (!games.is_empty()).then(|| Shelf { id: id.to_string(), title: title.to_string(), games })
        })
        .collect()
}

pub fn parse_search(json: &Value) -> Vec<CatalogGame> {
    let mut games = Vec::new();
    for item in json["items"].as_array().into_iter().flatten().filter(|i| i["type"].as_str().is_none_or(|t| t == "app")) {
        let app_id = item["id"].as_u64().and_then(|n| u32::try_from(n).ok());
        push(&mut games, app_id.map(|app_id| CatalogGame {
            app_id,
            title: plain(item["name"].as_str().unwrap_or("")),
            image: image(app_id),
            price: price(item["price"]["final"].as_u64(), item["price"]["currency"].as_str()),
            discount: 0,
        }));
    }
    games
}

pub fn parse_details(app_id: u32, json: &Value) -> Option<CatalogDetails> {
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
        price: if d["is_free"].as_bool() == Some(true) { Some("Grátis".into()) } else { text(&d["price_overview"]["final_formatted"]) },
        score: d["metacritic"]["score"].as_u64(),
        screenshots: d["screenshots"].as_array().into_iter().flatten().filter_map(|s| picture(&s["path_full"])).take(12).collect(),
    })
}

async fn get(url: &str, query: &[(&str, &str)]) -> Result<Value> {
    let http = reqwest::Client::builder().user_agent(UA).timeout(Duration::from_secs(20)).build()?;
    let resp = http.get(url).query(query).send().await?;
    if resp.status().as_u16() == 429 {
        bail!("a loja pediu para esperar um pouco. Tente de novo em alguns minutos");
    }
    Ok(resp.error_for_status()?.json().await?)
}

pub async fn shelves() -> Result<Vec<Shelf>> {
    static CACHE: Mutex<Option<(Instant, Vec<Shelf>)>> = Mutex::new(None);
    if let Some((at, shelves)) = &*CACHE.lock().unwrap_or_else(|e| e.into_inner()) {
        if at.elapsed() < FRESH {
            return Ok(shelves.clone());
        }
    }
    let json = get("https://store.steampowered.com/api/featuredcategories/", &[("l", "brazilian"), ("cc", "BR")]).await?;
    let shelves = parse_shelves(&json);
    if shelves.is_empty() {
        bail!("a loja não devolveu nenhuma lista");
    }
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), shelves.clone()));
    Ok(shelves)
}

pub async fn search(text: &str) -> Result<Vec<CatalogGame>> {
    Ok(parse_search(&get("https://store.steampowered.com/api/storesearch/", &[("term", text), ("l", "brazilian"), ("cc", "BR")]).await?))
}

pub async fn details(app_id: u32) -> Result<Option<CatalogDetails>> {
    let id = app_id.to_string();
    Ok(parse_details(app_id, &get("https://store.steampowered.com/api/appdetails", &[("appids", &id), ("l", "brazilian"), ("cc", "BR")]).await?))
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
}
