//! Cover art from public sources that need no API key, for games no store gives art to
//! (emulated games, Riot, EA, manual entries):
//!
//! 1. Steam store search: many PC and Switch games are also on Steam; its CDN has the
//!    portrait cover, the hero banner and the logo.
//! 2. Wikipedia: the game's article infobox image (a cover, or a logo when wide) and the
//!    official website from the same infobox, whose preview image (`og:image`) is the
//!    game's key art (League of Legends, Valorant...).

use crate::models::GameRecord;
use anyhow::Result;
use std::time::Duration;

const UA: &str = "FriendoLauncher/1.0 (personal game launcher; cover art lookup)";
const STEAM_CDN: &str = "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps";

/// Lowercase words only: "Battlefield™ 2042" and "battlefield 2042" match; a trailing
/// version ("MONOPOLY v1.0") and edition marks are dropped.
pub fn normalize_title(title: &str) -> String {
    let lower = title.to_lowercase();
    let cleaned: String = lower.chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    let mut words: Vec<&str> = cleaned.split_whitespace().collect();
    while let Some(last) = words.last() {
        let is_version = last.len() > 1 && last.starts_with('v') && last[1..].chars().all(|c| c.is_ascii_digit());
        let is_number_part = words.len() > 1 && last.chars().all(|c| c.is_ascii_digit()) && {
            // "v1 0" from "v1.0": the 0 after a version word.
            let prev = words[words.len() - 2];
            prev.len() > 1 && prev.starts_with('v') && prev[1..].chars().all(|c| c.is_ascii_digit())
        };
        if is_version || is_number_part {
            words.pop();
        } else {
            break;
        }
    }
    words.join(" ")
}

/// Whether a store or article name is this game (not a DLC, soundtrack or another game).
pub fn same_game(game_title: &str, candidate: &str) -> bool {
    let a = normalize_title(game_title);
    let b = normalize_title(candidate);
    if a.is_empty() || b.is_empty() {
        return false;
    }
    if a == b {
        return true;
    }
    // Only the same name: "TowerFall Ascension" or "Monopoly Madness" could be another game.
    false
}

/// The image file named in an article's infobox (`| image = Foo cover art.jpg`).
pub fn infobox_image(wikitext: &str) -> Option<String> {
    for line in wikitext.lines() {
        let l = line.trim_start().trim_start_matches('|').trim();
        let Some((key, value)) = l.split_once('=') else { continue };
        let key = key.trim().to_lowercase();
        if !matches!(key.as_str(), "image" | "cover" | "logo") {
            continue;
        }
        let v = value.trim().trim_start_matches("[[").trim();
        let v = v.strip_prefix("File:").or_else(|| v.strip_prefix("Image:")).unwrap_or(v);
        let name = v.split(['|', ']', '<', '{']).next().unwrap_or("").trim();
        let lower = name.to_lowercase();
        if [".jpg", ".jpeg", ".png", ".svg", ".webp", ".gif"].iter().any(|e| lower.ends_with(e)) {
            return Some(name.to_string());
        }
    }
    None
}

/// The official website in an infobox (`| website = {{URL|https://...}}`).
pub fn infobox_website(wikitext: &str) -> Option<String> {
    for line in wikitext.lines() {
        let l = line.trim_start().trim_start_matches('|').trim();
        let Some((key, value)) = l.split_once('=') else { continue };
        if key.trim().to_lowercase() != "website" {
            continue;
        }
        let start = value.find("http")?;
        let url: String = value[start..].chars().take_while(|c| !matches!(c, '|' | '}' | ' ' | ']' | '<')).collect();
        return Some(url);
    }
    None
}

/// `og:image` of an HTML page (the picture shown when the page is shared).
pub fn og_image(html: &str) -> Option<String> {
    let mut rest = html;
    while let Some(i) = rest.find("<meta") {
        rest = &rest[i + 5..];
        let tag = &rest[..rest.find('>').unwrap_or(rest.len())];
        let low = tag.to_lowercase();
        if low.contains("og:image") && !low.contains("og:image:") {
            let c = low.find("content=")?;
            let quote = tag[c + 8..].chars().next()?;
            let value = &tag[c + 9..];
            let end = value.find(quote)?;
            return Some(value[..end].replace("&amp;", "&"));
        }
    }
    None
}

const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36";

/// An `og:image` the launcher can show: https with a real host. A path is resolved
/// against the site; plain http is upgraded (the launcher only loads https images).
pub fn usable_image_url(url: &str, site: &str) -> Option<String> {
    let url = url.trim();
    let absolute = if url.starts_with("//") {
        format!("https:{url}")
    } else if url.starts_with('/') {
        let origin: String = site.splitn(4, '/').take(3).collect::<Vec<_>>().join("/");
        format!("{origin}{url}")
    } else {
        url.to_string()
    };
    let absolute = absolute.replacen("http://", "https://", 1);
    let host = absolute.strip_prefix("https://")?.split(['/', '?']).next()?;
    (host.contains('.') && !host.ends_with('.')).then_some(absolute)
}

/// A wide image (a logo) goes to the logo slot; a cover-shaped one to the box art.
pub fn is_wide(width: u64, height: u64) -> bool {
    height == 0 || width as f64 / height as f64 > 1.45
}

fn client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder().user_agent(UA).timeout(Duration::from_secs(10)).build()?)
}

async fn exists(http: &reqwest::Client, url: &str) -> bool {
    http.head(url).send().await.map(|r| r.status().is_success()).unwrap_or(false)
}

/// Fills the missing art slots of `game`. Returns whether anything was found.
pub async fn apply_public_art(game: &mut GameRecord) -> Result<bool> {
    let http = client()?;
    let mut found = steam_art(&http, game).await.unwrap_or(false);
    if game.box_art_path.is_none() || game.hero_path.is_none() {
        found |= wikipedia_art(&http, game).await.unwrap_or(false);
    }
    Ok(found)
}

async fn steam_art(http: &reqwest::Client, game: &mut GameRecord) -> Result<bool> {
    let url = format!(
        "https://store.steampowered.com/api/storesearch/?term={}&l=english&cc=US",
        crate::providers::win_util::url_encode_component(&normalize_title(&game.title))
    );
    let json: serde_json::Value = http.get(&url).send().await?.json().await?;
    let Some(id) = json["items"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|i| same_game(&game.title, i["name"].as_str().unwrap_or("")))
        .and_then(|i| i["id"].as_u64())
    else {
        return Ok(false);
    };
    let mut found = false;
    let slots: [(&str, &mut Option<String>); 3] = [
        ("library_600x900_2x.jpg", &mut game.box_art_path),
        ("library_hero.jpg", &mut game.hero_path),
        ("logo.png", &mut game.logo_path),
    ];
    for (file, slot) in slots {
        if slot.is_none() {
            let u = format!("{STEAM_CDN}/{id}/{file}");
            if exists(http, &u).await {
                *slot = Some(u);
                found = true;
            }
        }
    }
    Ok(found)
}

async fn wiki_get(http: &reqwest::Client, query: &[(&str, &str)]) -> Result<serde_json::Value> {
    for attempt in 0..3 {
        let res = http.get("https://en.wikipedia.org/w/api.php").query(query).send().await?;
        // Wikipedia asks fast clients to slow down.
        if res.status().as_u16() == 429 && attempt < 2 {
            tokio::time::sleep(Duration::from_secs(3 * (attempt + 1))).await;
            continue;
        }
        return Ok(res.error_for_status()?.json().await?);
    }
    anyhow::bail!("Wikipedia ocupada")
}

/// The game's official website from Wikidata (P856), when the article does not name it.
async fn wikidata_site(http: &reqwest::Client, page: &str) -> Option<String> {
    let props = wiki_get(http, &[("action", "query"), ("format", "json"), ("titles", page), ("prop", "pageprops"), ("redirects", "1")])
        .await
        .ok()?;
    let item = props["query"]["pages"].as_object()?.values().next()?["pageprops"]["wikibase_item"].as_str()?.to_string();
    let data: serde_json::Value = http
        .get(format!("https://www.wikidata.org/wiki/Special:EntityData/{item}.json"))
        .send()
        .await
        .ok()?
        .json()
        .await
        .ok()?;
    let urls: Vec<String> = data["entities"][&item]["claims"]["P856"]
        .as_array()?
        .iter()
        .filter_map(|c| c["mainsnak"]["datavalue"]["value"].as_str().map(str::to_string))
        .collect();
    pick_official_site(&urls)
}

/// Of a game's official sites, the international one (League of Legends also lists
/// Garena's Taiwan site first).
pub fn pick_official_site(urls: &[String]) -> Option<String> {
    let regional = |u: &str| {
        let host = u.split("://").nth(1).unwrap_or(u).split('/').next().unwrap_or("");
        host.contains("garena") || [".tw", ".cn", ".kr", ".jp", ".vn", ".ru"].iter().any(|t| host.ends_with(t))
    };
    urls.iter().find(|u| !regional(u)).or_else(|| urls.first()).cloned()
}

async fn wikipedia_art(http: &reqwest::Client, game: &mut GameRecord) -> Result<bool> {
    let term = format!("{} video game", normalize_title(&game.title));
    let search = wiki_get(http, &[("action", "query"), ("format", "json"), ("list", "search"), ("srsearch", &term), ("srlimit", "3")]).await?;
    let Some(page) = search["query"]["search"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| r["title"].as_str())
        .find(|t| same_game(&game.title, &t.replace("(video game)", "")))
        .map(str::to_string)
    else {
        return Ok(false);
    };
    let parsed = wiki_get(
        http,
        &[("action", "parse"), ("format", "json"), ("page", &page), ("prop", "wikitext"), ("section", "0"), ("redirects", "1")],
    )
    .await?;
    let text = parsed["parse"]["wikitext"]["*"].as_str().unwrap_or("");
    let mut found = false;

    if let Some(file) = infobox_image(text) {
        let title = format!("File:{file}");
        let info = wiki_get(
            http,
            &[("action", "query"), ("format", "json"), ("titles", &title), ("prop", "imageinfo"), ("iiprop", "url|size"), ("iiurlwidth", "600")],
        )
        .await?;
        if let Some(ii) = info["query"]["pages"].as_object().and_then(|p| p.values().next()).and_then(|p| p["imageinfo"].get(0)) {
            let (w, h) = (ii["width"].as_u64().unwrap_or(0), ii["height"].as_u64().unwrap_or(0));
            let url = ii["thumburl"].as_str().or(ii["url"].as_str()).map(str::to_string);
            let slot = if is_wide(w, h) { &mut game.logo_path } else { &mut game.box_art_path };
            if slot.is_none() && url.is_some() {
                *slot = url;
                found = true;
            }
        }
    }

    if game.hero_path.is_none() {
        let site = match infobox_website(text) {
            Some(s) => Some(s),
            None => wikidata_site(http, &page).await,
        };
        if let Some(site) = site {
            // Some sites turn away anything that does not look like a browser.
            let page = http.get(&site).header(reqwest::header::USER_AGENT, BROWSER_UA).send().await;
            if let Ok(res) = page {
                if let Ok(html) = res.text().await {
                    if let Some(img) = og_image(&html).and_then(|u| usable_image_url(&u, &site)) {
                        game.hero_path = Some(img);
                        found = true;
                    }
                }
            }
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_normalize_and_match() {
        assert_eq!(normalize_title("Battlefield™ 2042"), "battlefield 2042");
        assert_eq!(normalize_title("MONOPOLY v1.0"), "monopoly");
        assert!(same_game("Battlefield™ 2042", "Battlefield 2042"));
        assert!(!same_game("Monopoly", "Monopoly Madness"), "an extra word can be another game");
        assert!(same_game("VALORANT", "Valorant"));
        assert!(!same_game("Boomerang Fu", "Boomerang Fu - Street Food DLC"));
        assert!(!same_game("League of Legends", "Ruined King: A League of Legends Story"));
        assert!(!same_game("Monopoly", "Alien Monopoly"));
    }

    #[test]
    fn infobox_gives_the_cover_and_the_site() {
        let text = "{{Infobox video game\n| title = Super Mario Party Jamboree\n| image = Super Mario Party Jamboree cover art.jpg\n| developer = Nintendo\n| website = {{URL|https://www.leagueoflegends.com/}}\n}}";
        assert_eq!(infobox_image(text).as_deref(), Some("Super Mario Party Jamboree cover art.jpg"));
        assert_eq!(infobox_website(text).as_deref(), Some("https://www.leagueoflegends.com/"));
        assert_eq!(infobox_image("| image = [[File:Logo.svg|200px]]").as_deref(), Some("Logo.svg"));
        assert_eq!(infobox_image("| image = "), None);
    }

    #[test]
    fn only_real_https_images() {
        assert_eq!(usable_image_url("http://towerfall-game/newsite/a.jpg", "http://www.towerfall-game.com/"), None);
        assert_eq!(
            usable_image_url("/assets/share.jpg", "https://playruneterra.com/pt-br/").as_deref(),
            Some("https://playruneterra.com/assets/share.jpg")
        );
        assert_eq!(usable_image_url("http://x.com/a.jpg", "").as_deref(), Some("https://x.com/a.jpg"));
        assert_eq!(usable_image_url("//cdn.x.io/a.jpg", "").as_deref(), Some("https://cdn.x.io/a.jpg"));
    }

    #[test]
    fn the_international_site_wins() {
        let urls = vec!["https://lol.garena.tw/".to_string(), "https://www.leagueoflegends.com/".to_string()];
        assert_eq!(pick_official_site(&urls).as_deref(), Some("https://www.leagueoflegends.com/"));
        assert_eq!(pick_official_site(&["https://playvalorant.com".to_string()]).as_deref(), Some("https://playvalorant.com"));
        assert_eq!(pick_official_site(&[]), None);
    }

    #[test]
    fn og_image_and_shape() {
        let html = r#"<head><meta property="og:image:width" content="1"><meta property="og:image" content="https://x.io/a.jpg?w=1&amp;h=2"></head>"#;
        assert_eq!(og_image(html).as_deref(), Some("https://x.io/a.jpg?w=1&h=2"));
        assert!(is_wide(600, 229), "a logo");
        assert!(!is_wide(316, 316), "a square cover");
        assert!(!is_wide(600, 900));
    }
}
