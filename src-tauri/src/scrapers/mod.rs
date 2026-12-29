use crate::db::Database;
use crate::models::{ArtworkChoice, GameInsights, GameProviderId, GameRecord, SpeedrunEntry};
use crate::providers::{win_util, xbox};
use crate::vault::SecretVault;
use anyhow::{anyhow, Result};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub mod backdrops;
pub mod catalog;
pub mod catalog_index;
pub mod metadata_proxy;
pub mod play_modes;
pub mod public_art;

#[derive(Debug, Clone, Default)]
pub struct SkraperEntry {
    pub description: Option<String>,
    pub developer: Option<String>,
    pub genre: Option<String>,
    pub release_year: Option<String>,
    pub players: Option<String>,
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
#[derive(Debug, Clone)]
pub struct ScrapeOutcome {
    pub game: GameRecord,
    pub complete: bool,
}

pub async fn scrape_game_metadata(
    db: &Database,
    vault: &SecretVault,
    game_id: &str,
) -> Result<GameRecord> {
    Ok(scrape_game_metadata_with_outcome(db, vault, game_id).await?.game)
}

pub async fn scrape_game_metadata_with_outcome(
    db: &Database,
    vault: &SecretVault,
    game_id: &str,
) -> Result<ScrapeOutcome> {
    let mut game = db
        .get_game(game_id)?
        .ok_or_else(|| anyhow!("{}", crate::i18n::msg("err.saves.game_not_found")))?;

    let settings = db.get_settings();
    let locale = crate::i18n::resolve_locale(&settings.language);

    // Stage 1: Skraper `gamelist.xml` beside ROM or inside install_dir
    apply_skraper_gamelist(&mut game);

    // Stage 2: Native Store Keyless APIs (Microsoft DisplayCatalog / Steam Store appdetails)
    if game.provider == GameProviderId::Xbox {
        if let Some(store_id) = game.store_id.clone() {
            if let Ok(Some(meta)) = xbox::fetch_display_catalog_metadata(&store_id, locale).await {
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
            let _ = apply_steam_appdetails(&mut game, appid, locale).await;
        }
    }

    let personal_sgdb = vault
        .get_secret("steamgriddb_key")
        .ok()
        .flatten()
        .filter(|k| !k.trim().is_empty());
    let personal_igdb_id = vault
        .get_secret("igdb_client_id")
        .ok()
        .flatten()
        .filter(|k| !k.trim().is_empty());
    let personal_igdb_secret = vault
        .get_secret("igdb_client_secret")
        .ok()
        .flatten()
        .filter(|k| !k.trim().is_empty());
    let personal_igdb_token = vault
        .get_secret("igdb_access_token")
        .ok()
        .flatten()
        .filter(|k| !k.trim().is_empty());
    let has_personal_igdb =
        personal_igdb_id.is_some() && (personal_igdb_token.is_some() || personal_igdb_secret.is_some());

    // Stage 3: SteamGridDB v2 with user's personal key (if configured)
    if needs_artwork(&game) {
        if let Some(ref sgdb_key) = personal_sgdb {
            let _ = apply_steamgriddb(&mut game, sgdb_key).await;
        }
    }

    // Stage 3a: Shared Cloudflare Worker metadata proxy (SteamGridDB + IGDB) for any provider
    // without a personal key. Keys live exclusively as Cloudflare Secrets on the Worker.
    let mut proxy_transient_error = false;
    let want_proxy_sgdb = personal_sgdb.is_none() && needs_artwork(&game);
    let want_proxy_igdb = !has_personal_igdb && needs_metadata_enrichment(&game);
    if want_proxy_sgdb || want_proxy_igdb {
        if let Some(proxy_url) = metadata_proxy::resolve_proxy_base_url(&settings) {
            if let Ok(client) = http_client() {
                match metadata_proxy::fetch_proxy_metadata(
                    &client,
                    &proxy_url,
                    &game,
                    want_proxy_sgdb,
                    want_proxy_igdb,
                )
                .await
                {
                    Ok(proxy_meta) => {
                        metadata_proxy::apply_proxy_metadata(&mut game, &proxy_meta);
                        if proxy_meta.degraded {
                            proxy_transient_error = true;
                        }
                    }
                    Err(_) => {
                        proxy_transient_error = true;
                    }
                }
            }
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

    // Stage 5: IGDB v4 with user's personal Twitch/IGDB credentials (if configured)
    if has_personal_igdb && needs_metadata_enrichment(&game) {
        if let Some(client_id) = personal_igdb_id {
            let token = match personal_igdb_token {
                Some(t) => Some(t),
                None => match personal_igdb_secret {
                    Some(secret) => exchange_twitch_igdb_token(&client_id, &secret).await.ok(),
                    None => None,
                },
            };
            if let Some(tok) = token {
                let _ = apply_igdb_v4(&mut game, &client_id, &tok).await;
            }
        }
    }

    // Merge atomically into the latest persisted DB record so user/session edits made while
    // network requests were in flight are never lost, and keep retry eligibility on transient proxy errors.
    let mark_scraped = !proxy_transient_error;
    let merged = db.merge_scraped_metadata(game_id, &game, mark_scraped)?;
    Ok(ScrapeOutcome {
        game: merged,
        complete: mark_scraped,
    })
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
        tokio::time::sleep(Duration::from_millis(350)).await;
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
    game.box_art_path.is_none()
        || game.hero_path.is_none()
        || game.logo_path.is_none()
        || game.banner_path.is_none()
        || game.icon_path.is_none()
}

pub fn needs_metadata_enrichment(game: &GameRecord) -> bool {
    needs_artwork(game)
        || game.description.is_none()
        || game.genres.is_empty()
        || game.developer.is_none()
        || game.release_year.is_none()
        || game.screenshots.is_empty()
        || game.trailer_url.is_none()
        || game.igdb_rating.is_none()
}

/// Searches selectable online artwork options for a game & slot (`cover`, `hero`, `logo`, `banner`, `icon`).
/// Uses personal SteamGridDB key when present; otherwise queries the shared Cloudflare Worker proxy.
pub async fn search_game_artwork(
    db: &Database,
    vault: &SecretVault,
    game_id: &str,
    slot: &str,
    query_override: Option<String>,
    limit: Option<usize>,
) -> Result<Vec<ArtworkChoice>> {
    let slot_norm = slot.trim().to_ascii_lowercase();
    if !matches!(slot_norm.as_str(), "cover" | "hero" | "logo" | "banner" | "icon") {
        return Err(anyhow!("{}", crate::i18n::msg("err.scraper.invalid_slot")));
    }
    let game = db
        .get_game(game_id)?
        .ok_or_else(|| anyhow!("{}", crate::i18n::msg("err.saves.game_not_found")))?;
    let max_items = limit.unwrap_or(16).clamp(1, 24);
    let client = http_client()?;

    if let Ok(Some(sgdb_key)) = vault.get_secret("steamgriddb_key") {
        if !sgdb_key.trim().is_empty() {
            let title = query_override
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&game.title);
            let steam_appid = if query_override.as_deref().map(str::trim).unwrap_or("").is_empty()
                && game.provider == GameProviderId::Steam
            {
                game.provider_game_id.parse::<u32>().ok()
            } else {
                None
            };
            let direct =
                search_steamgriddb_artwork_direct(&client, &sgdb_key, title, steam_appid, &slot_norm, max_items)
                    .await
                    .unwrap_or_default();
            if !direct.is_empty() {
                return Ok(direct);
            }
        }
    }

    let settings = db.get_settings();
    if let Some(proxy_url) = metadata_proxy::resolve_proxy_base_url(&settings) {
        return metadata_proxy::fetch_proxy_artwork(
            &client,
            &proxy_url,
            &game,
            &slot_norm,
            query_override.as_deref(),
            max_items,
        )
        .await;
    }

    Ok(Vec::new())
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
            if let Some(ref players_raw) = entry.players {
                let (tags, max_local) = play_modes::from_players_text(players_raw);
                play_modes::merge_into(game, &tags, max_local);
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
            players: child_text(node, "players"),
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

async fn apply_steam_appdetails(game: &mut GameRecord, appid: u32, locale: &str) -> Result<()> {
    let client = http_client()?;
    let langs = if crate::i18n::is_english(locale) {
        ["english", "brazilian"]
    } else {
        ["brazilian", "english"]
    };
    for lang in langs {
        let url = format!(
            "https://store.steampowered.com/api/appdetails?appids={appid}&l={lang}&cc=BR"
        );
        let resp = client.get(&url).send().await?;
        if !resp.status().is_success() {
            continue;
        }
        let json: serde_json::Value = resp.json().await?;
        apply_steam_appdetails_json(game, appid, &json);
        if game.description.is_some() {
            break;
        }
    }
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
    if let Some(cats) = data.get("categories") {
        let tags = play_modes::from_steam_categories(cats);
        play_modes::merge_into(game, &tags, None);
        game.play_modes_checked_at = Some(chrono::Utc::now().timestamp_millis());
    }
    if game.hero_path.is_none() {
        game.hero_path = data
            .get("background_raw")
            .or_else(|| data.get("background"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
    }
}

async fn resolve_sgdb_id(
    client: &reqwest::Client,
    auth: &str,
    title: &str,
    steam_appid: Option<u32>,
) -> Option<u64> {
    if let Some(appid) = steam_appid {
        let url = format!("https://www.steamgriddb.com/api/v2/games/steam/{appid}");
        if let Ok(resp) = client.get(&url).header("Authorization", auth).send().await {
            if resp.status().is_success() {
                if let Ok(j) = resp.json::<serde_json::Value>().await {
                    if let Some(id) = j.pointer("/data/id").and_then(|v| v.as_u64()) {
                        return Some(id);
                    }
                }
            }
        }
    }
    let cleaned = metadata_proxy::clean_search_title(title);
    if cleaned.is_empty() {
        return None;
    }
    let search_url = format!(
        "https://www.steamgriddb.com/api/v2/search/autocomplete/{}",
        win_util::url_encode_component(&cleaned)
    );
    let resp = client.get(&search_url).header("Authorization", auth).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let j: serde_json::Value = resp.json().await.ok()?;
    let arr = j.get("data")?.as_array()?;
    let target = public_art::normalize_title(&cleaned);
    let mut best_id = None;
    let mut best_score = i32::MIN;
    for (idx, g) in arr.iter().enumerate() {
        let Some(id) = g.get("id").and_then(|v| v.as_u64()) else { continue };
        let name = g.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let cand = public_art::normalize_title(name);
        let mut score = if cand == target {
            120
        } else if cand.starts_with(&target) {
            80
        } else if cand.contains(&target) {
            55
        } else {
            10
        };
        if (cand.contains("soundtrack") || cand.contains("ost") || cand.contains("demo"))
            && !target.contains("soundtrack")
            && !target.contains("ost")
        {
            score -= 50;
        }
        score -= (idx as i32) * 3;
        if score > best_score {
            best_score = score;
            best_id = Some(id);
        }
    }
    best_id
}

fn sgdb_slot_url(gid: u64, slot: &str, limit: usize) -> String {
    let lim = limit.clamp(1, 24);
    match slot {
        "cover" => format!("https://www.steamgriddb.com/api/v2/grids/game/{gid}?dimensions=600x900&nsfw=false&humor=false&limit={lim}"),
        "banner" => format!("https://www.steamgriddb.com/api/v2/grids/game/{gid}?dimensions=460x215,920x430&nsfw=false&humor=false&limit={lim}"),
        "hero" => format!("https://www.steamgriddb.com/api/v2/heroes/game/{gid}?nsfw=false&humor=false&limit={lim}"),
        "logo" => format!("https://www.steamgriddb.com/api/v2/logos/game/{gid}?nsfw=false&humor=false&limit={lim}"),
        "icon" => format!("https://www.steamgriddb.com/api/v2/icons/game/{gid}?nsfw=false&humor=false&limit={lim}"),
        _ => format!("https://www.steamgriddb.com/api/v2/grids/game/{gid}?dimensions=600x900&nsfw=false&humor=false&limit={lim}"),
    }
}

async fn search_steamgriddb_artwork_direct(
    client: &reqwest::Client,
    api_key: &str,
    title: &str,
    steam_appid: Option<u32>,
    slot: &str,
    limit: usize,
) -> Result<Vec<ArtworkChoice>> {
    let auth = format!("Bearer {api_key}");
    let Some(gid) = resolve_sgdb_id(client, &auth, title, steam_appid).await else {
        return Ok(Vec::new());
    };
    let resp = client
        .get(sgdb_slot_url(gid, slot, limit))
        .header("Authorization", &auth)
        .send()
        .await?;
    if !resp.status().is_success() {
        return Ok(Vec::new());
    }
    let json: serde_json::Value = resp.json().await?;
    let Some(arr) = json.get("data").and_then(|v| v.as_array()) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for (idx, item) in arr.iter().enumerate() {
        if item.get("nsfw").and_then(|v| v.as_bool()).unwrap_or(false)
            || item.get("humor").and_then(|v| v.as_bool()).unwrap_or(false)
        {
            continue;
        }
        let Some(url) = item.get("url").and_then(|v| v.as_str()) else { continue };
        if !metadata_proxy::is_allowed_media_url(url) {
            continue;
        }
        let thumb = item
            .get("thumb")
            .and_then(|v| v.as_str())
            .filter(|t| metadata_proxy::is_allowed_media_url(t))
            .unwrap_or(url);
        let id = item
            .get("id")
            .and_then(|v| v.as_u64())
            .map(|n| format!("sgdb-{n}"))
            .unwrap_or_else(|| format!("sgdb-{idx}"));
        out.push(ArtworkChoice {
            id,
            url: url.to_string(),
            thumb: thumb.to_string(),
            width: item.get("width").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
            height: item.get("height").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
            source: "steamgriddb".into(),
            style: item.get("style").and_then(|v| v.as_str()).map(str::to_string),
            author: item.pointer("/author/name").and_then(|v| v.as_str()).map(str::to_string),
        });
        if out.len() >= limit {
            break;
        }
    }
    Ok(out)
}

async fn apply_steamgriddb(game: &mut GameRecord, api_key: &str) -> Result<()> {
    let client = http_client()?;
    let auth = format!("Bearer {api_key}");
    let steam_appid = if game.provider == GameProviderId::Steam {
        game.provider_game_id.parse::<u32>().ok()
    } else {
        None
    };

    let Some(gid) = resolve_sgdb_id(&client, &auth, &game.title, steam_appid).await else {
        return Ok(());
    };

    // The five art slots are independent: ask for the missing ones in parallel.
    let slot = |missing: bool, kind: &'static str| {
        let client = &client;
        let auth = &auth;
        async move {
            if missing {
                fetch_sgdb_first_url(client, auth, &sgdb_slot_url(gid, kind, 4)).await
            } else {
                None
            }
        }
    };
    let (cover, hero, logo, banner, icon) = tokio::join!(
        slot(game.box_art_path.is_none(), "cover"),
        slot(game.hero_path.is_none(), "hero"),
        slot(game.logo_path.is_none(), "logo"),
        slot(game.banner_path.is_none(), "banner"),
        slot(game.icon_path.is_none(), "icon"),
    );
    if game.box_art_path.is_none() {
        game.box_art_path = cover;
    }
    if game.hero_path.is_none() {
        game.hero_path = hero;
    }
    if game.logo_path.is_none() {
        game.logo_path = logo;
    }
    if game.banner_path.is_none() {
        game.banner_path = banner;
    }
    if game.icon_path.is_none() {
        game.icon_path = icon;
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

fn pick_best_igdb_candidate<'a>(arr: &'a [serde_json::Value], title: &str) -> Option<&'a serde_json::Value> {
    let target = public_art::normalize_title(&metadata_proxy::clean_search_title(title));
    arr.iter()
        .enumerate()
        .max_by_key(|(idx, g)| {
            let name = g.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let cand = public_art::normalize_title(name);
            let mut score: i32 = if cand == target {
                120
            } else if cand.starts_with(&target) {
                80
            } else if cand.contains(&target) {
                55
            } else {
                10
            };
            if let Some(gt) = g.pointer("/game_type/type").and_then(|v| v.as_str()) {
                match gt.to_ascii_lowercase().as_str() {
                    "main game" => score += 30,
                    "remake" | "remaster" | "expanded game" => score += 20,
                    "dlc" | "expansion" | "bundle" | "mod" | "pack" | "episode" => score -= 35,
                    _ => {}
                }
            }
            if g.pointer("/cover/image_id").and_then(|v| v.as_str()).is_some() {
                score += 8;
            }
            if g.get("summary").and_then(|v| v.as_str()).is_some() {
                score += 6;
            }
            score -= *idx as i32;
            score
        })
        .map(|(_, g)| g)
}

async fn apply_igdb_v4(
    game: &mut GameRecord,
    client_id: &str,
    access_token: &str,
) -> Result<()> {
    let client = http_client()?;
    let escaped_title = metadata_proxy::escape_apicalypse_search(&game.title);
    if escaped_title.is_empty() {
        return Ok(());
    }
    let body = format!(
        "search \"{escaped_title}\"; fields name,summary,storyline,game_type.type,total_rating,total_rating_count,aggregated_rating,rating,cover.image_id,artworks.image_id,screenshots.image_id,genres.name,involved_companies.developer,involved_companies.company.name,first_release_date,videos.name,videos.video_id,{}; limit 8;",
        play_modes::IGDB_FIELDS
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
    let Some(best) = pick_best_igdb_candidate(&arr, &game.title) else {
        return Ok(());
    };

    let (tags, max_local) = play_modes::from_igdb(best);
    play_modes::merge_into(game, &tags, max_local);
    if !tags.is_empty() {
        game.play_modes_checked_at = Some(chrono::Utc::now().timestamp_millis());
    }
    if game.description.is_none() {
        game.description = best
            .get("summary")
            .or_else(|| best.get("storyline"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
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
            for s in shots.iter().take(8) {
                if let Some(img_id) = s.get("image_id").and_then(|v| v.as_str()) {
                    game.screenshots.push(format!(
                        "https://images.igdb.com/igdb/image/upload/t_1080p/{img_id}.jpg"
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
        if let Some(companies) = best.get("involved_companies").and_then(|v| v.as_array()) {
            let dev = companies
                .iter()
                .find(|ic| ic.get("developer").and_then(|v| v.as_bool()).unwrap_or(false))
                .or_else(|| companies.first());
            game.developer = dev
                .and_then(|ic| ic.pointer("/company/name"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
        }
    }
    if game.release_year.is_none() {
        if let Some(ts) = best.get("first_release_date").and_then(|v| v.as_i64()) {
            if let Some(dt) = chrono::DateTime::from_timestamp(ts, 0) {
                game.release_year = Some(dt.format("%Y").to_string());
            }
        }
    }
    if game.igdb_rating.is_none() {
        let raw_rating = best
            .get("total_rating")
            .or_else(|| best.get("aggregated_rating"))
            .or_else(|| best.get("rating"))
            .and_then(|v| v.as_f64());
        if let Some(r) = raw_rating {
            let rounded = r.round() as i64;
            if (1..=100).contains(&rounded) {
                game.igdb_rating = Some(rounded as u8);
            }
        }
    }
    if game.trailer_url.is_none() {
        if let Some(videos) = best.get("videos").and_then(|v| v.as_array()) {
            let picked = videos.iter().max_by_key(|v| {
                let name = v.get("name").and_then(|x| x.as_str()).unwrap_or("").to_ascii_lowercase();
                if name.contains("launch trailer") { 40 }
                else if name.contains("official trailer") { 35 }
                else if name.contains("gameplay trailer") { 30 }
                else if name.contains("trailer") { 20 }
                else { 5 }
            });
            if let Some(vid) = picked.and_then(|v| v.get("video_id")).and_then(|v| v.as_str()) {
                let url = format!("https://www.youtube.com/watch?v={vid}");
                if metadata_proxy::is_allowed_trailer_url(&url) {
                    game.trailer_url = Some(url);
                }
            }
        }
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// Play modes (co-op, split screen, online...): background fill for games that
// were scraped before modes existed. New scrapes fill them on their own.
// ---------------------------------------------------------------------------

/// Looked-up tags and local player count. `None` = try again later (offline,
/// rate limited, server error); `Some(empty)` = the source has nothing on it.
type ModesLookup = Option<(Vec<String>, Option<u8>)>;

async fn steam_play_modes(client: &reqwest::Client, appid: u32) -> ModesLookup {
    let url = format!("https://store.steampowered.com/api/appdetails?appids={appid}&filters=categories");
    let resp = client.get(&url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let json: serde_json::Value = resp.json().await.ok()?;
    let cats = json.pointer(&format!("/{appid}/data/categories")).cloned().unwrap_or_default();
    Some((play_modes::from_steam_categories(&cats), None))
}

fn norm_match_title(raw: &str) -> String {
    metadata_proxy::clean_search_title(raw)
        .chars()
        .map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Conservative Steam title match for non-Steam / emulator games (e.g. "Boomerang Fu",
/// "Tricky Towers", "TowerFall" -> "TowerFall Ascension"), rejecting DLCs and sequels.
fn pick_steam_store_match(target_title: &str, items: &[serde_json::Value]) -> Option<u32> {
    let target = norm_match_title(target_title);
    if target.len() < 3 {
        return None;
    }
    const SAFE_EDITION_SUFFIXES: &[&str] = &[
        "ascension",
        "definitive edition",
        "deluxe edition",
        "deluxe",
        "complete edition",
        "complete",
        "remastered",
        "hd",
        "ultimate edition",
        "ultimate",
        "goty",
        "game of the year",
        "anniversary edition",
    ];
    let mut fallback: Option<u32> = None;
    for item in items {
        let Some(appid) = item.get("id").and_then(|v| v.as_u64()).and_then(|v| u32::try_from(v).ok()) else {
            continue;
        };
        let Some(name) = item.get("name").and_then(|v| v.as_str()) else {
            continue;
        };
        let cand = norm_match_title(name);
        if cand == target {
            return Some(appid);
        }
        if fallback.is_none() {
            if let Some(rest) = cand.strip_prefix(&target).and_then(|r| r.strip_prefix(' ')) {
                if SAFE_EDITION_SUFFIXES.contains(&rest) {
                    fallback = Some(appid);
                }
            }
        }
    }
    fallback
}

/// Keyless public Steam Store fallback for multiplatform games on emulators or other stores
/// when IGDB / proxy did not provide play modes.
/// Returns `None` on transient network/HTTP errors and `Some((empty, None))` when Steam had no match.
async fn steam_search_play_modes(client: &reqwest::Client, title: &str) -> ModesLookup {
    let clean = metadata_proxy::clean_search_title(title);
    if clean.len() < 3 {
        return Some((Vec::new(), None));
    }
    let encoded = win_util::url_encode_component(&clean);
    let url = format!("https://store.steampowered.com/api/storesearch/?term={encoded}&l=english&cc=US");
    let resp = client.get(&url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let json: serde_json::Value = resp.json().await.ok()?;
    let items = json.get("items").and_then(|v| v.as_array())?;
    let Some(appid) = pick_steam_store_match(&clean, items) else {
        return Some((Vec::new(), None));
    };
    steam_play_modes(client, appid).await
}

async fn igdb_play_modes(client: &reqwest::Client, client_id: &str, token: &str, title: &str) -> ModesLookup {
    let escaped = metadata_proxy::escape_apicalypse_search(title);
    if escaped.is_empty() {
        return Some((Vec::new(), None));
    }
    let body = format!(
        "search \"{escaped}\"; fields name,game_type.type,{}; limit 8;",
        play_modes::IGDB_FIELDS
    );
    let resp = client
        .post("https://api.igdb.com/v4/games")
        .header("Client-ID", client_id)
        .header("Authorization", format!("Bearer {token}"))
        .body(body)
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let arr: Vec<serde_json::Value> = resp.json().await.ok()?;
    Some(
        pick_best_igdb_candidate(&arr, title)
            .map(play_modes::from_igdb)
            .unwrap_or_default(),
    )
}

/// Fills play modes for up to `limit` games never looked up, favourites and recent
/// games first. Steam games ask the store (no key needed); the others ask IGDB with
/// the personal key, else the shared proxy. Returns how many games got new modes.
pub async fn fill_play_modes(db: &Database, vault: &SecretVault, limit: usize) -> Result<usize> {
    use futures_util::StreamExt;

    let settings = db.get_settings();
    let mut games: Vec<(GameRecord, u64)> = db
        .list_games()?
        .into_iter()
        .filter(|g| g.play_modes_checked_at.is_none() && g.provider != GameProviderId::WindowsApp)
        .map(|g| {
            let rev = db.play_modes_revision(&g.id);
            (g, rev)
        })
        .collect();
    games.sort_by(|(a, _), (b, _)| {
        b.favorite
            .cmp(&a.favorite)
            .then_with(|| b.last_played_at.cmp(&a.last_played_at))
    });
    games.truncate(limit);
    if games.is_empty() {
        return Ok(0);
    }

    let client = http_client()?;
    let secret = |k: &str| vault.get_secret(k).ok().flatten().filter(|v| !v.trim().is_empty());
    let igdb_id = secret("igdb_client_id");
    let igdb_token = match (&igdb_id, secret("igdb_access_token")) {
        (Some(_), Some(token)) => Some(token),
        (Some(id), None) => match secret("igdb_client_secret") {
            // One token exchange for the whole run, not one per game.
            Some(sec) => exchange_twitch_igdb_token(id, &sec).await.ok(),
            None => None,
        },
        _ => None,
    };
    let proxy = metadata_proxy::resolve_proxy_base_url(&settings);

    let lookups = futures_util::stream::iter(games.into_iter().map(|(game, start_rev)| {
        let client = &client;
        let (igdb_id, igdb_token, proxy) = (&igdb_id, &igdb_token, &proxy);
        async move {
            // Stage 0: local Skraper gamelist.xml `<players>` for ROMs/emulators.
            let mut local_game = game.clone();
            let before_local_tags = local_game.play_modes.len();
            let before_local_max = local_game.max_local_players;
            if local_game.provider == GameProviderId::Emulator {
                apply_skraper_gamelist(&mut local_game);
            }
            let mut merged_tags = local_game.play_modes.clone();
            let mut merged_max = local_game.max_local_players;
            let had_local = !merged_tags.is_empty() || merged_max.is_some();
            let mut detected_this_run =
                local_game.play_modes.len() > before_local_tags || local_game.max_local_players != before_local_max;

            let steam_appid = (game.provider == GameProviderId::Steam)
                .then(|| game.provider_game_id.parse::<u32>().ok())
                .flatten();
            let mut proxy_lacked_field = false;
            let (remote, remote_ok) = if let Some(appid) = steam_appid {
                let res = steam_play_modes(client, appid).await;
                let ok = res.is_some();
                (res, ok)
            } else if let (Some(id), Some(token)) = (igdb_id, igdb_token) {
                let res = igdb_play_modes(client, id, token, &game.title).await;
                let ok = res.is_some();
                (res, ok)
            } else if let Some(base) = proxy {
                match metadata_proxy::fetch_proxy_metadata(client, base, &game, false, true).await {
                    Ok(meta) if !meta.degraded => match meta.play_modes {
                        Some(modes) => (Some((modes, meta.max_local_players)), true),
                        None => {
                            // Deployed proxy is an older build without `playModes`.
                            proxy_lacked_field = true;
                            (None, false)
                        }
                    },
                    _ => (None, false),
                }
            } else {
                (None, true)
            };

            if let Some((tags, max_local)) = remote {
                if !tags.is_empty() || max_local.is_some_and(|n| n > 1) {
                    detected_this_run = true;
                }
                merged_tags.extend(tags);
                if let Some(n) = max_local.filter(|n| *n > 1) {
                    merged_max = Some(merged_max.map_or(n, |cur| cur.max(n)));
                }
            }

            // Stage 2: keyless Steam Store fallback for multiplatform emulator / non-Steam games
            // when IGDB/proxy had no modes (or an older proxy omitted the field), even if
            // residual tags like `multiplayer` remain from an earlier manual edit reset.
            let mut stage2_ok = true;
            if steam_appid.is_none() && !detected_this_run {
                match steam_search_play_modes(client, &game.title).await {
                    Some((tags, max_local)) => {
                        merged_tags.extend(tags);
                        if let Some(n) = max_local.filter(|n| *n > 1) {
                            merged_max = Some(merged_max.map_or(n, |cur| cur.max(n)));
                        }
                    }
                    None => {
                        stage2_ok = false;
                    }
                }
            }

            let found = if !merged_tags.is_empty() || merged_max.is_some() {
                Some((merged_tags, merged_max))
            } else if (!remote_ok || !stage2_ok || proxy_lacked_field) && !had_local {
                // Never cache transient network errors or an older proxy omitting `playModes`.
                None
            } else {
                Some((Vec::new(), None))
            };
            (game.id, start_rev, found)
        }
    }))
    // A few at a time: the Steam store and IGDB rate-limit bursts.
    .buffer_unordered(3)
    .collect::<Vec<_>>()
    .await;

    let now = chrono::Utc::now().timestamp_millis();
    let mut changed = 0;
    for (id, start_rev, found) in lookups {
        let Some((tags, max_local)) = found else { continue };
        let tags = play_modes::normalize(&tags);
        if db.set_play_modes_checked(&id, &tags, max_local, now, Some(start_rev))? && !tags.is_empty() {
            changed += 1;
        }
    }
    Ok(changed)
}

/// Fetches rich editorial insights for a game: Wikipedia REST Summary (`pt` -> `en`) +
/// Speedrun.com API v1 top world records!
pub async fn fetch_game_insights(game: &GameRecord) -> Result<GameInsights> {
    let client = http_client()?;
    // Independent sources: fetch both at once instead of one after the other.
    let ((wiki_summary, wiki_url), speedruns) = tokio::join!(
        fetch_wikipedia_summary(&client, &game.title),
        fetch_speedrun_records(&client, &game.title),
    );
    let speedruns = speedruns.unwrap_or_default();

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
                if (1950..=2100).contains(&y) {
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

    #[test]
    fn steam_store_match_is_conservative() {
        let items = vec![
            serde_json::json!({"id": 965680, "name": "Boomerang Fu"}),
            serde_json::json!({"id": 4629160, "name": "Boomerang Fu - Street Food DLC"}),
            serde_json::json!({"id": 251470, "name": "TowerFall Ascension"}),
            serde_json::json!({"id": 999999, "name": "Hades II"}),
        ];
        assert_eq!(pick_steam_store_match("Boomerang Fu", &items), Some(965680));
        assert_eq!(pick_steam_store_match("TowerFall", &items), Some(251470));
        assert_eq!(pick_steam_store_match("Hades", &items), None);
    }

}
