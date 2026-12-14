use crate::db::Database;
use crate::models::{GameInsights, GameProviderId, GameRecord, SpeedrunEntry};
use crate::providers::{win_util, xbox};
use crate::vault::SecretVault;
use anyhow::{anyhow, Result};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub mod backdrops;
pub mod public_art;

#[derive(Debug, Clone, Default)]
pub struct SkraperEntry {
    pub description: Option<String>,
    pub developer: Option<String>,
    pub genre: Option<String>,
    pub release_year: Option<String>,
    pub image_path: Option<String>,
    pub marquee_path: Option<String>,
    pub thumbnail_path: Option<String>,
    pub video_path: Option<String>,
}

fn http_client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .user_agent("FriendoLauncher/1.0 (https://friendo.local)")
        .timeout(Duration::from_secs(12))
        .build()?)
}

/// Runs the cascading metadata & artwork scraper for a single game:
/// 1. Local store art + Skraper `gamelist.xml`
/// 2. Microsoft Store DisplayCatalog (Xbox) / Steam Store `appdetails` (Steam)
/// 3. SteamGridDB v2 (using DPAPI `steamgriddb_key`)
/// 4. iiDB (`iidb-api.iisu.network`)
/// 5. IGDB v4 (using DPAPI `igdb_client_id` + `igdb_access_token` or `igdb_client_secret`)
pub async fn scrape_game_metadata(
    db: &Database,
    vault: &SecretVault,
    game_id: &str,
) -> Result<GameRecord> {
    let mut game = db
        .get_game(game_id)?
        .ok_or_else(|| anyhow!("Jogo não encontrado para scraping: {game_id}"))?;

    // Stage 1: Skraper `gamelist.xml` beside ROM or inside install_dir
    apply_skraper_gamelist(&mut game);

    // Stage 2: Native Store Keyless APIs (Microsoft DisplayCatalog / Steam Store appdetails)
    if game.provider == GameProviderId::Xbox {
        if let Some(store_id) = game.store_id.clone() {
            if let Ok(Some(meta)) = xbox::fetch_display_catalog_metadata(&store_id).await {
                if game.box_art_path.is_none() {
                    game.box_art_path = meta.poster_url;
                }
                if game.hero_path.is_none() {
                    game.hero_path = meta.hero_url;
                }
                if game.logo_path.is_none() {
                    game.logo_path = meta.logo_url;
                }
                if game.description.is_none() {
                    game.description = meta.description;
                }
                if game.developer.is_none() {
                    game.developer = meta.developer;
                }
                if game.release_year.is_none() {
                    game.release_year = meta.release_year;
                }
                if game.genres.is_empty() && !meta.genres.is_empty() {
                    game.genres = meta.genres;
                }
                if game.screenshots.is_empty() && !meta.screenshots.is_empty() {
                    game.screenshots = meta.screenshots;
                }
            }
        }
    } else if game.provider == GameProviderId::Steam {
        if let Ok(appid) = game.provider_game_id.parse::<u32>() {
            let _ = apply_steam_appdetails(&mut game, appid).await;
        }
    }

    // Stage 3: SteamGridDB v2 (DPAPI `steamgriddb_key`) when any primary art slot is missing
    if needs_artwork(&game) {
        if let Ok(Some(sgdb_key)) = vault.get_secret("steamgriddb_key") {
            let _ = apply_steamgriddb(&mut game, &sgdb_key).await;
        }
    }

    // Stage 3b: keyless public art (Steam store search, Wikipedia) for games no store
    // gives art to: emulated, Riot, EA, manual. Apps (Discord, Chrome...) are not games.
    if needs_artwork(&game) && wants_public_art(&game.provider) {
        let _ = public_art::apply_public_art(&mut game).await;
    }

    // Stage 4: iiDB (`https://iidb-api.iisu.network`) keyless retro & multi-platform art fallback
    if needs_artwork(&game) || game.description.is_none() {
        let _ = apply_iidb(&mut game).await;
    }

    // Stage 5: IGDB v4 (DPAPI `igdb_client_id` + `igdb_access_token` / `igdb_client_secret`)
    if needs_artwork(&game) || game.description.is_none() || game.genres.is_empty() {
        if let Ok(Some(client_id)) = vault.get_secret("igdb_client_id") {
            let token = match vault.get_secret("igdb_access_token").ok().flatten() {
                Some(t) => Some(t),
                None => {
                    if let Ok(Some(secret)) = vault.get_secret("igdb_client_secret") {
                        exchange_twitch_igdb_token(&client_id, &secret).await.ok()
                    } else {
                        None
                    }
                }
            };
            if let Some(tok) = token {
                let _ = apply_igdb_v4(&mut game, &client_id, &tok).await;
            }
        }
    }

    game.scrape_state = "scraped".into();
    db.save_game_exact(&game)?;
    Ok(game)
}

/// Batch-scrapes games missing artwork or metadata up to `limit`.
pub async fn scrape_library_batch(
    db: &Database,
    vault: &SecretVault,
    limit: usize,
) -> Result<usize> {
    let games = db.list_games()?;
    let mut updated = 0usize;
    for g in games {
        if updated >= limit {
            break;
        }
        if g.scrape_state == "scraped" && !needs_artwork(&g) && g.description.is_some() {
            continue;
        }
        if scrape_game_metadata(db, vault, &g.id).await.is_ok() {
            updated += 1;
        }
    }
    Ok(updated)
}

/// Steam and Xbox games already get art from their stores; apps are not games.
pub fn wants_public_art(provider: &GameProviderId) -> bool {
    !matches!(provider, GameProviderId::Steam | GameProviderId::Xbox | GameProviderId::WindowsApp)
}

/// No picture at all for the game's tile (cover, banner or hero).
pub fn has_no_cover(game: &GameRecord) -> bool {
    game.box_art_path.is_none() && game.banner_path.is_none() && game.hero_path.is_none()
}

fn needs_artwork(game: &GameRecord) -> bool {
    game.box_art_path.is_none() || game.hero_path.is_none() || game.logo_path.is_none()
}

fn apply_skraper_gamelist(game: &mut GameRecord) {
    let mut search_dirs: Vec<PathBuf> = Vec::new();
    if let Some(ref exe) = game.executable_path {
        if let Some(parent) = Path::new(exe).parent() {
            search_dirs.push(parent.to_path_buf());
        }
    }
    if let Some(ref dir) = game.install_dir {
        let p = PathBuf::from(dir);
        if !search_dirs.contains(&p) {
            search_dirs.push(p);
        }
    }

    let rom_filename = game
        .executable_path
        .as_deref()
        .and_then(|p| Path::new(p).file_name())
        .and_then(|s| s.to_str())
        .unwrap_or(&game.title);

    for dir in search_dirs {
        let xml_path = dir.join("gamelist.xml");
        if !xml_path.is_file() {
            continue;
        }
        let Ok(xml) = fs::read_to_string(&xml_path) else {
            continue;
        };
        if let Some(entry) = parse_skraper_gamelist_xml(&xml, rom_filename, &dir) {
            if game.description.is_none() {
                game.description = entry.description;
            }
            if game.developer.is_none() {
                game.developer = entry.developer;
            }
            if game.release_year.is_none() {
                game.release_year = entry.release_year;
            }
            if game.genres.is_empty() {
                if let Some(g) = entry.genre {
                    game.genres.push(g);
                }
            }
            if game.box_art_path.is_none() {
                game.box_art_path = entry.thumbnail_path.or(entry.image_path.clone());
            }
            if game.hero_path.is_none() {
                game.hero_path = entry.image_path;
            }
            if game.logo_path.is_none() {
                game.logo_path = entry.marquee_path;
            }
            if game.trailer_url.is_none() {
                game.trailer_url = entry.video_path;
            }
            break;
        }
    }
}

/// Parses Skraper / EmulationStation `gamelist.xml` matching by ROM filename or game title.
pub fn parse_skraper_gamelist_xml(
    xml: &str,
    rom_filename: &str,
    base_dir: &Path,
) -> Option<SkraperEntry> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let target_lower = rom_filename.to_lowercase();

    for node in doc.descendants().filter(|n| n.has_tag_name("game")) {
        let path_text = child_text(node, "path").unwrap_or_default().to_lowercase();
        let name_text = child_text(node, "name").unwrap_or_default().to_lowercase();
        let path_file = Path::new(&path_text)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase();

        if path_file != target_lower
            && !path_text.ends_with(&target_lower)
            && name_text != target_lower
        {
            continue;
        }

        let resolve_rel = |raw: Option<String>| -> Option<String> {
            let s = raw?;
            let clean = s.trim().trim_start_matches("./").trim_start_matches(".\\");
            let joined = base_dir.join(clean);
            Some(joined.to_string_lossy().into_owned())
        };

        let release_year = child_text(node, "releasedate").and_then(|d| {
            let trimmed = d.trim();
            if trimmed.len() >= 4 {
                Some(trimmed[0..4].to_string())
            } else {
                None
            }
        });

        return Some(SkraperEntry {
            description: child_text(node, "desc"),
            developer: child_text(node, "developer").or_else(|| child_text(node, "publisher")),
            genre: child_text(node, "genre"),
            release_year,
            image_path: resolve_rel(child_text(node, "image")),
            marquee_path: resolve_rel(child_text(node, "marquee")),
            thumbnail_path: resolve_rel(child_text(node, "thumbnail")),
            video_path: resolve_rel(child_text(node, "video")),
        });
    }
    None
}

fn child_text(node: roxmltree::Node<'_, '_>, tag: &str) -> Option<String> {
    node.children()
        .find(|c| c.has_tag_name(tag))
        .and_then(|c| c.text())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

async fn apply_steam_appdetails(game: &mut GameRecord, appid: u32) -> Result<()> {
    let client = http_client()?;
    let url = format!(
        "https://store.steampowered.com/api/appdetails?appids={appid}&l=portuguese"
    );
    let resp = client.get(&url).send().await?;
    if !resp.status().is_success() {
        return Ok(());
    }
    let json: serde_json::Value = resp.json().await?;
    apply_steam_appdetails_json(game, appid, &json);
    Ok(())
}

pub fn apply_steam_appdetails_json(game: &mut GameRecord, appid: u32, json: &serde_json::Value) {
    let key = appid.to_string();
    let Some(entry) = json.get(&key) else {
        return;
    };
    if entry.get("success").and_then(|v| v.as_bool()) != Some(true) {
        return;
    }
    let Some(data) = entry.get("data") else {
        return;
    };

    if game.description.is_none() {
        game.description = data
            .get("short_description")
            .and_then(|v| v.as_str())
            .map(strip_basic_html)
            .filter(|s| !s.is_empty());
    }
    if game.developer.is_none() {
        game.developer = data
            .get("developers")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
    }
    if game.release_year.is_none() {
        if let Some(date_str) = data.pointer("/release_date/date").and_then(|v| v.as_str()) {
            if let Some(yr) = extract_year_4digits(date_str) {
                game.release_year = Some(yr);
            }
        }
    }
    if game.genres.is_empty() {
        if let Some(arr) = data.get("genres").and_then(|v| v.as_array()) {
            for g in arr {
                if let Some(desc) = g.get("description").and_then(|v| v.as_str()) {
                    game.genres.push(desc.to_string());
                }
            }
        }
    }
    if game.screenshots.is_empty() {
        if let Some(arr) = data.get("screenshots").and_then(|v| v.as_array()) {
            for s in arr.iter().take(8) {
                if let Some(url) = s
                    .get("path_full")
                    .or_else(|| s.get("path_thumbnail"))
                    .and_then(|v| v.as_str())
                {
                    game.screenshots.push(url.to_string());
                }
            }
        }
    }
    if game.trailer_url.is_none() {
        if let Some(movies) = data.get("movies").and_then(|v| v.as_array()) {
            if let Some(first) = movies.first() {
                let mp4 = first
                    .pointer("/mp4/max")
                    .or_else(|| first.pointer("/mp4/480"))
                    .or_else(|| first.pointer("/webm/max"))
                    .or_else(|| first.pointer("/webm/480"))
                    .or_else(|| first.get("hls_h264"))
                    .and_then(|v| v.as_str());
                if let Some(url) = mp4 {
                    game.trailer_url = Some(url.to_string());
                }
            }
        }
    }
    if game.hero_path.is_none() {
        game.hero_path = data
            .get("background_raw")
            .or_else(|| data.get("background"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
    }
}

async fn apply_steamgriddb(game: &mut GameRecord, api_key: &str) -> Result<()> {
    let client = http_client()?;
    let auth = format!("Bearer {api_key}");

    // 1. Resolve SteamGridDB game ID (exact Steam AppID lookup or title autocomplete)
    let mut sgdb_id: Option<u64> = None;
    if game.provider == GameProviderId::Steam {
        if let Ok(appid) = game.provider_game_id.parse::<u32>() {
            let url = format!("https://www.steamgriddb.com/api/v2/games/steam/{appid}");
            if let Ok(resp) = client.get(&url).header("Authorization", &auth).send().await {
                if resp.status().is_success() {
                    if let Ok(j) = resp.json::<serde_json::Value>().await {
                        sgdb_id = j.pointer("/data/id").and_then(|v| v.as_u64());
                    }
                }
            }
        }
    }
    if sgdb_id.is_none() {
        let search_url = format!(
            "https://www.steamgriddb.com/api/v2/search/autocomplete/{}",
            win_util::url_encode_component(&game.title)
        );
        if let Ok(resp) = client
            .get(&search_url)
            .header("Authorization", &auth)
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(j) = resp.json::<serde_json::Value>().await {
                    sgdb_id = j
                        .get("data")
                        .and_then(|v| v.as_array())
                        .and_then(|a| a.first())
                        .and_then(|g| g.get("id"))
                        .and_then(|v| v.as_u64());
                }
            }
        }
    }

    let Some(gid) = sgdb_id else {
        return Ok(());
    };

    if game.box_art_path.is_none() {
        game.box_art_path = fetch_sgdb_first_url(
            &client,
            &auth,
            &format!("https://www.steamgriddb.com/api/v2/grids/game/{gid}?dimensions=600x900"),
        )
        .await;
    }
    if game.hero_path.is_none() {
        game.hero_path = fetch_sgdb_first_url(
            &client,
            &auth,
            &format!("https://www.steamgriddb.com/api/v2/heroes/game/{gid}"),
        )
        .await;
    }
    if game.logo_path.is_none() {
        game.logo_path = fetch_sgdb_first_url(
            &client,
            &auth,
            &format!("https://www.steamgriddb.com/api/v2/logos/game/{gid}"),
        )
        .await;
    }
    if game.icon_path.is_none() {
        game.icon_path = fetch_sgdb_first_url(
            &client,
            &auth,
            &format!("https://www.steamgriddb.com/api/v2/icons/game/{gid}"),
        )
        .await;
    }

    Ok(())
}

async fn fetch_sgdb_first_url(
    client: &reqwest::Client,
    auth: &str,
    url: &str,
) -> Option<String> {
    let resp = client.get(url).header("Authorization", auth).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let json: serde_json::Value = resp.json().await.ok()?;
    json.get("data")?
        .as_array()?
        .first()?
        .get("url")?
        .as_str()
        .map(|s| s.to_string())
}

async fn apply_iidb(game: &mut GameRecord) -> Result<()> {
    let client = reqwest::Client::builder()
        .user_agent("FriendoLauncher/1.0")
        .timeout(Duration::from_secs(6))
        .build()?;
    let url = format!(
        "https://iidb-api.iisu.network/v1/games/search?q={}&platform={}",
        win_util::url_encode_component(&game.title),
        win_util::url_encode_component(&game.platform_id)
    );
    let resp = client.get(&url).send().await?;
    if !resp.status().is_success() {
        return Ok(());
    }
    let json: serde_json::Value = resp.json().await?;
    let item = json
        .get("results")
        .or_else(|| json.get("games"))
        .or_else(|| json.get("data"))
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .or_else(|| json.as_array().and_then(|a| a.first()));

    if let Some(entry) = item {
        if game.box_art_path.is_none() {
            game.box_art_path = entry
                .get("boxArtUrl")
                .or_else(|| entry.get("box_art"))
                .or_else(|| entry.get("cover"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
        }
        if game.hero_path.is_none() {
            game.hero_path = entry
                .get("heroUrl")
                .or_else(|| entry.get("hero"))
                .or_else(|| entry.get("banner"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
        }
        if game.logo_path.is_none() {
            game.logo_path = entry
                .get("logoUrl")
                .or_else(|| entry.get("logo"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
        }
        if game.icon_path.is_none() {
            game.icon_path = entry
                .get("iconUrl")
                .or_else(|| entry.get("icon"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
        }
        if game.description.is_none() {
            game.description = entry
                .get("description")
                .or_else(|| entry.get("summary"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
        }
    }
    Ok(())
}

async fn exchange_twitch_igdb_token(client_id: &str, client_secret: &str) -> Result<String> {
    let client = http_client()?;
    let url = format!(
        "https://id.twitch.tv/oauth2/token?client_id={}&client_secret={}&grant_type=client_credentials",
        win_util::url_encode_component(client_id),
        win_util::url_encode_component(client_secret)
    );
    let resp = client.post(&url).send().await?;
    let json: serde_json::Value = resp.json().await?;
    json.get("access_token")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| anyhow!("Falha ao obter token IGDB"))
}

async fn apply_igdb_v4(
    game: &mut GameRecord,
    client_id: &str,
    access_token: &str,
) -> Result<()> {
    let client = http_client()?;
    let escaped_title = game.title.replace('"', "");
    let body = format!(
        "search \"{escaped_title}\"; fields name,summary,cover.image_id,artworks.image_id,screenshots.image_id,genres.name,involved_companies.company.name,first_release_date; limit 3;"
    );
    let resp = client
        .post("https://api.igdb.com/v4/games")
        .header("Client-ID", client_id)
        .header("Authorization", format!("Bearer {access_token}"))
        .body(body)
        .send()
        .await?;
    if !resp.status().is_success() {
        return Ok(());
    }
    let arr: Vec<serde_json::Value> = resp.json().await.unwrap_or_default();
    let Some(best) = arr.first() else {
        return Ok(());
    };

    if game.description.is_none() {
        game.description = best
            .get("summary")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
    }
    if game.box_art_path.is_none() {
        if let Some(img_id) = best.pointer("/cover/image_id").and_then(|v| v.as_str()) {
            game.box_art_path = Some(format!(
                "https://images.igdb.com/igdb/image/upload/t_cover_big_2x/{img_id}.jpg"
            ));
        }
    }
    if game.hero_path.is_none() {
        if let Some(img_id) = best
            .get("artworks")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
            .and_then(|a| a.get("image_id"))
            .and_then(|v| v.as_str())
        {
            game.hero_path = Some(format!(
                "https://images.igdb.com/igdb/image/upload/t_1080p/{img_id}.jpg"
            ));
        }
    }
    if game.screenshots.is_empty() {
        if let Some(shots) = best.get("screenshots").and_then(|v| v.as_array()) {
            for s in shots.iter().take(6) {
                if let Some(img_id) = s.get("image_id").and_then(|v| v.as_str()) {
                    game.screenshots.push(format!(
                        "https://images.igdb.com/igdb/image/upload/t_screenshot_big/{img_id}.jpg"
                    ));
                }
            }
        }
    }
    if game.genres.is_empty() {
        if let Some(gs) = best.get("genres").and_then(|v| v.as_array()) {
            for g in gs {
                if let Some(name) = g.get("name").and_then(|v| v.as_str()) {
                    game.genres.push(name.to_string());
                }
            }
        }
    }
    if game.developer.is_none() {
        game.developer = best
            .get("involved_companies")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
            .and_then(|ic| ic.pointer("/company/name"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
    }
    if game.release_year.is_none() {
        if let Some(ts) = best.get("first_release_date").and_then(|v| v.as_i64()) {
            if let Some(dt) = chrono::DateTime::from_timestamp(ts, 0) {
                game.release_year = Some(dt.format("%Y").to_string());
            }
        }
    }

    Ok(())
}

/// Fetches rich editorial insights for a game: Wikipedia REST Summary (`pt` -> `en`) +
/// Speedrun.com API v1 top world records!
pub async fn fetch_game_insights(game: &GameRecord) -> Result<GameInsights> {
    let client = http_client()?;
    let (wiki_summary, wiki_url) = fetch_wikipedia_summary(&client, &game.title).await;
    let speedruns = fetch_speedrun_records(&client, &game.title)
        .await
        .unwrap_or_default();

    Ok(GameInsights {
        game_id: game.id.clone(),
        wikipedia_summary: wiki_summary,
        wikipedia_url: wiki_url,
        speedruns,
    })
}

async fn fetch_wikipedia_summary(
    client: &reqwest::Client,
    title: &str,
) -> (Option<String>, Option<String>) {
    let slug = win_util::url_encode_component(&title.trim().replace(' ', "_"));
    for lang in ["pt", "en"] {
        let url = format!("https://{lang}.wikipedia.org/api/rest_v1/page/summary/{slug}");
        if let Ok(resp) = client.get(&url).send().await {
            if resp.status().is_success() {
                if let Ok(json) = resp.json::<serde_json::Value>().await {
                    let page_type = json.get("type").and_then(|v| v.as_str()).unwrap_or("");
                    if page_type == "disambiguation" {
                        continue;
                    }
                    let extract = json
                        .get("extract")
                        .and_then(|v| v.as_str())
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty());
                    let page_url = json
                        .pointer("/content_urls/desktop/page")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    if extract.is_some() {
                        return (extract, page_url);
                    }
                }
            }
        }
    }

    // Fallback: English Wikipedia opensearch for `<title> video game`
    let search_url = format!(
        "https://en.wikipedia.org/w/api.php?action=opensearch&search={}&limit=1&namespace=0&format=json",
        win_util::url_encode_component(&format!("{title} video game"))
    );
    if let Ok(resp) = client.get(&search_url).send().await {
        if let Ok(arr) = resp.json::<serde_json::Value>().await {
            if let Some(best_title) = arr
                .as_array()
                .and_then(|a| a.get(1))
                .and_then(|v| v.as_array())
                .and_then(|a| a.first())
                .and_then(|v| v.as_str())
            {
                let slug2 = win_util::url_encode_component(&best_title.replace(' ', "_"));
                let url2 = format!("https://en.wikipedia.org/api/rest_v1/page/summary/{slug2}");
                if let Ok(r2) = client.get(&url2).send().await {
                    if let Ok(j2) = r2.json::<serde_json::Value>().await {
                        let extract = j2
                            .get("extract")
                            .and_then(|v| v.as_str())
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty());
                        let page_url = j2
                            .pointer("/content_urls/desktop/page")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string());
                        return (extract, page_url);
                    }
                }
            }
        }
    }

    (None, None)
}

async fn fetch_speedrun_records(
    client: &reqwest::Client,
    title: &str,
) -> Result<Vec<SpeedrunEntry>> {
    let search_url = format!(
        "https://www.speedrun.com/api/v1/games?name={}&max=3",
        win_util::url_encode_component(title)
    );
    let resp = client.get(&search_url).send().await?;
    if !resp.status().is_success() {
        return Ok(Vec::new());
    }
    let json: serde_json::Value = resp.json().await?;
    let Some(sr_game_id) = json
        .get("data")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .and_then(|g| g.get("id"))
        .and_then(|v| v.as_str())
    else {
        return Ok(Vec::new());
    };

    let rec_url = format!(
        "https://www.speedrun.com/api/v1/games/{sr_game_id}/records?top=1&embed=category,players"
    );
    let r2 = client.get(&rec_url).send().await?;
    if !r2.status().is_success() {
        return Ok(Vec::new());
    }
    let rec_json: serde_json::Value = r2.json().await?;
    Ok(parse_speedrun_records_json(&rec_json))
}

pub fn parse_speedrun_records_json(json: &serde_json::Value) -> Vec<SpeedrunEntry> {
    let mut out = Vec::new();
    let Some(boards) = json.get("data").and_then(|v| v.as_array()) else {
        return out;
    };

    for board in boards.iter().take(6) {
        let category = board
            .pointer("/category/data/name")
            .and_then(|v| v.as_str())
            .unwrap_or("Any%")
            .to_string();

        let Some(run_wrap) = board
            .get("runs")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
        else {
            continue;
        };
        let Some(run) = run_wrap.get("run") else {
            continue;
        };

        let secs = run
            .pointer("/times/primary_t")
            .or_else(|| run.pointer("/times/realtime_t"))
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        if secs <= 0.0 {
            continue;
        }

        let runner = board
            .pointer("/players/data")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
            .and_then(|p| {
                p.pointer("/names/international")
                    .or_else(|| p.get("name"))
                    .and_then(|v| v.as_str())
            })
            .unwrap_or("Runner")
            .to_string();

        let video_url = run
            .pointer("/videos/links")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
            .and_then(|l| l.get("uri"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let date = run
            .get("date")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());

        out.push(SpeedrunEntry {
            category,
            runner,
            time_formatted: format_speedrun_duration(secs),
            video_url,
            date,
        });
    }

    out
}

pub fn format_speedrun_duration(total_seconds: f64) -> String {
    let secs_int = total_seconds.floor() as u64;
    let h = secs_int / 3600;
    let m = (secs_int % 3600) / 60;
    let s = secs_int % 60;
    if h > 0 {
        format!("{h}h {m:02}m {s:02}s")
    } else if m > 0 {
        format!("{m}m {s:02}s")
    } else {
        format!("{total_seconds:.2}s")
    }
}

fn strip_basic_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&quot;", "\"")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
        .trim()
        .to_string()
}

fn extract_year_4digits(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    if bytes.len() < 4 {
        return None;
    }
    for w in bytes.windows(4) {
        if w.iter().all(|b| b.is_ascii_digit()) {
            let s = std::str::from_utf8(w).ok()?;
            if let Ok(y) = s.parse::<u32>() {
                if (1970..=2035).contains(&y) {
                    return Some(s.to_string());
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_skraper_gamelist_xml() {
        let xml = r#"
        <gameList>
            <game>
                <path>./Chrono Trigger (USA).sfc</path>
                <name>Chrono Trigger</name>
                <desc>Clássico RPG de viagem no tempo da Square.</desc>
                <developer>Square</developer>
                <genre>RPG</genre>
                <releasedate>19950311T000000</releasedate>
                <image>./media/images/Chrono Trigger.png</image>
                <marquee>./media/wheel/Chrono Trigger.png</marquee>
                <video>./media/videos/Chrono Trigger.mp4</video>
            </game>
        </gameList>"#;
        let entry =
            parse_skraper_gamelist_xml(xml, "Chrono Trigger (USA).sfc", Path::new(r"C:\ROMS\snes"))
                .unwrap();
        assert_eq!(entry.developer.as_deref(), Some("Square"));
        assert_eq!(entry.release_year.as_deref(), Some("1995"));
        assert!(entry.marquee_path.unwrap().contains("wheel"));
        assert!(entry.video_path.unwrap().ends_with(".mp4"));
    }

    #[test]
    fn formats_speedrun_records_and_durations() {
        assert_eq!(format_speedrun_duration(5025.0), "1h 23m 45s");
        assert_eq!(format_speedrun_duration(125.0), "2m 05s");

        let sample = serde_json::json!({
            "data": [{
                "category": { "data": { "name": "Any%" } },
                "players": { "data": [{ "names": { "international": "Linkus7" } }] },
                "runs": [{
                    "run": {
                        "date": "2025-02-10",
                        "times": { "primary_t": 2712.0 },
                        "videos": { "links": [{ "uri": "https://youtu.be/abc123" }] }
                    }
                }]
            }]
        });
        let entries = parse_speedrun_records_json(&sample);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].category, "Any%");
        assert_eq!(entries[0].runner, "Linkus7");
        assert_eq!(entries[0].time_formatted, "45m 12s");
    }
}
