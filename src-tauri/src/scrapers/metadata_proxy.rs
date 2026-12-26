use crate::models::{ArtworkChoice, GameProviderId, GameRecord, ShellSettings};
use crate::providers::win_util;
use crate::vault::SecretVault;
use anyhow::{anyhow, Result};
use serde::Deserialize;

/// Public Cloudflare Worker proxy maintained for Friendo Launcher.
/// Holds SteamGridDB and IGDB credentials strictly as server-side Cloudflare Secrets.
pub const DEFAULT_METADATA_PROXY_URL: &str =
    "https://friendo-metadata-proxy.cleber-costa-santana.workers.dev";

const ALLOWED_MEDIA_HOSTS: &[&str] = &[
    "cdn2.steamgriddb.com",
    "cdn.steamgriddb.com",
    "images.igdb.com",
];

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ProxyMetadataResponse {
    pub title: String,
    pub steam_grid_db_id: Option<u64>,
    pub igdb_id: Option<u64>,
    pub box_art_url: Option<String>,
    pub hero_url: Option<String>,
    pub logo_url: Option<String>,
    pub banner_url: Option<String>,
    pub icon_url: Option<String>,
    pub description: Option<String>,
    pub developer: Option<String>,
    pub release_year: Option<String>,
    pub genres: Vec<String>,
    pub screenshots: Vec<String>,
    pub trailer_url: Option<String>,
    pub igdb_rating: Option<u8>,
    /// `scrapers::play_modes` tags (`None` when an older proxy omits the field).
    pub play_modes: Option<Vec<String>>,
    pub max_local_players: Option<u8>,
    pub sources_used: Vec<String>,
    #[serde(skip)]
    pub degraded: bool,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ProxyArtworkResponse {
    pub title: String,
    pub slot: String,
    pub steam_grid_db_id: Option<u64>,
    pub igdb_id: Option<u64>,
    pub items: Vec<ArtworkChoice>,
}

/// Returns the HTTPS base URL of the metadata proxy if enabled in settings.
pub fn resolve_proxy_base_url(settings: &ShellSettings) -> Option<String> {
    if !settings.shared_metadata_proxy_enabled {
        return None;
    }
    let custom = settings.shared_metadata_proxy_url.trim().trim_end_matches('/');
    if custom.is_empty() {
        return Some(DEFAULT_METADATA_PROXY_URL.to_string());
    }
    if custom.starts_with("https://") && custom.len() <= 240 && !custom.contains(char::is_whitespace) {
        Some(custom.to_string())
    } else {
        Some(DEFAULT_METADATA_PROXY_URL.to_string())
    }
}

/// True when the launcher can reach SteamGridDB/IGDB via personal keys OR the shared proxy.
pub fn has_metadata_source(vault: &SecretVault, settings: &ShellSettings) -> bool {
    let has_personal = vault.get_secret("steamgriddb_key").ok().flatten().is_some()
        || vault.get_secret("igdb_client_id").ok().flatten().is_some();
    has_personal || resolve_proxy_base_url(settings).is_some()
}

fn is_rom_tag_token(tok: &str) -> bool {
    let low = tok.trim().to_ascii_lowercase();
    if low.is_empty() {
        return false;
    }
    if matches!(
        low.as_str(),
        "usa" | "us" | "eur" | "europe" | "jpn" | "japan" | "world" | "asia" | "aus" | "australia"
            | "bra" | "brazil" | "kor" | "korea" | "chn" | "china" | "twn" | "taiwan" | "uk"
            | "fra" | "france" | "ger" | "germany" | "spa" | "spain" | "ita" | "italy"
            | "ned" | "netherlands" | "swe" | "sweden" | "can" | "canada"
            | "en" | "pt" | "pt-br" | "fr" | "de" | "es" | "it" | "ja" | "jp" | "ko" | "zh" | "ru" | "pl" | "nl" | "sv" | "no" | "da" | "fi"
            | "beta" | "proto" | "demo" | "sample" | "unl" | "unlicensed" | "pirate"
            | "ntsc" | "ntsc-u" | "ntsc-j" | "pal"
            | "snes" | "nes" | "gba" | "gbc" | "gb" | "nds" | "psx" | "ps1" | "ps2"
            | "!" | "!p" | "u" | "e" | "j" | "w"
    ) {
        return true;
    }
    if let Some(rest) = low.strip_prefix("rev") {
        // Match only ROM revision tags like "Rev 1", "Rev A", "Rev 1.1", "Rev1" — never words like "Revelations".
        let has_sep = rest.starts_with(char::is_whitespace) || rest.starts_with('.');
        let r = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '.').trim();
        if r.is_empty() {
            return false;
        }
        if !has_sep && !r.bytes().next().is_some_and(|b| b.is_ascii_digit()) {
            return false;
        }
        let is_single_letter = r.len() == 1 && r.bytes().all(|b| b.is_ascii_alphabetic());
        let is_numeric_rev = r.bytes().next().is_some_and(|b| b.is_ascii_digit())
            && r.len() <= 8
            && r.chars().all(|c| c.is_ascii_digit() || c == '.');
        return is_single_letter || is_numeric_rev;
    }
    if let Some(rest) = low.strip_prefix("disc").or_else(|| low.strip_prefix("disk")).or_else(|| low.strip_prefix("cd")) {
        let r = rest.trim();
        return !r.is_empty() && r.chars().all(|c| c.is_ascii_digit() || c == ' ' || c == 'o' || c == 'f');
    }
    if let Some(rest) = low.strip_prefix("beta").or_else(|| low.strip_prefix("proto")) {
        let r = rest.trim();
        return r.is_empty() || r.chars().all(|c| c.is_ascii_digit());
    }
    if let Some(rest) = low.strip_prefix('v') {
        return !rest.is_empty() && rest.len() <= 8 && rest.chars().all(|c| c.is_ascii_digit() || c == '.');
    }
    let bytes = low.as_bytes();
    if bytes.len() <= 3 && matches!(bytes[0], b'a' | b'b' | b'f' | b'h' | b'o' | b'p' | b't' | b'm') {
        return bytes[1..].iter().all(|b| b.is_ascii_digit());
    }
    false
}

fn is_rom_tag_group(inner: &str) -> bool {
    let trimmed = inner.trim();
    if trimmed.is_empty() {
        return false;
    }
    if is_rom_tag_token(trimmed) {
        return true;
    }
    let parts: Vec<&str> = trimmed
        .split([',', '+', '/', '|'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    !parts.is_empty() && parts.iter().all(|p| is_rom_tag_token(p))
}

/// Strips ROM region/revision tags and trademark symbols for cleaner search matching,
/// while preserving meaningful edition names such as `Control (Ultimate Edition)`.
pub fn clean_search_title(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    // Strip common ROM extensions if they leaked into the title.
    for ext in [".iso", ".chd", ".nsp", ".xci", ".rvz", ".wbfs", ".sfc", ".smc", ".nes", ".z64", ".n64", ".v64", ".gba", ".gbc", ".gb", ".nds", ".3ds", ".cia", ".bin", ".cue", ".zip", ".7z"] {
        if s.to_ascii_lowercase().ends_with(ext) && s.len() > ext.len() {
            s.truncate(s.len() - ext.len());
            break;
        }
    }
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '(' || ch == '[' {
            let close = if ch == '(' { ')' } else { ']' };
            if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == close) {
                let inner: String = chars[i + 1..i + 1 + rel_end].iter().collect();
                if is_rom_tag_group(&inner) {
                    out.push(' ');
                    i += rel_end + 2;
                    continue;
                }
            }
        }
        if matches!(ch, '™' | '®' | '©') {
            i += 1;
            continue;
        }
        out.push(if ch == '_' { ' ' } else { ch });
        i += 1;
    }
    let mut words: Vec<&str> = out.split_whitespace().collect();
    // Strip trailing dotted version tokens like "MONOPOLY v1.0" or "Game v1.2.3",
    // while preserving sequels/subtitles ("Danganronpa V3", "Custom Robo V2", "GTA V").
    while let Some(last) = words.last() {
        let low = last.to_ascii_lowercase();
        if let Some(rest) = low.strip_prefix('v') {
            if !rest.is_empty()
                && rest.len() <= 10
                && rest.contains('.')
                && rest.bytes().next().is_some_and(|b| b.is_ascii_digit())
                && rest.bytes().last().is_some_and(|b| b.is_ascii_digit())
                && rest.chars().all(|c| c.is_ascii_digit() || c == '.')
                && words.len() > 1
            {
                words.pop();
                continue;
            }
        }
        break;
    }
    words.join(" ")
}

/// Escapes title safely for IGDB Apicalypse `search "..."`.
pub fn escape_apicalypse_search(raw: &str) -> String {
    let cleaned = clean_search_title(raw);
    cleaned
        .chars()
        .map(|c| match c {
            '"' | '\\' | ';' | '\r' | '\n' | '\t' => ' ',
            c if c.is_control() => ' ',
            other => other,
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(100)
        .collect()
}

pub fn is_allowed_media_url(raw: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(raw.trim()) else {
        return false;
    };
    if url.scheme() != "https" {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    let lower = host.to_ascii_lowercase();
    ALLOWED_MEDIA_HOSTS.iter().any(|allowed| *allowed == lower)
}

pub fn is_allowed_trailer_url(raw: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(raw.trim()) else {
        return false;
    };
    if url.scheme() != "https" {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    let lower = host.to_ascii_lowercase();
    if lower != "www.youtube.com" && lower != "youtube.com" && lower != "youtu.be" {
        return false;
    }
    if lower == "youtu.be" {
        let id = url.path().trim_start_matches('/');
        return (6..=20).contains(&id.len())
            && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    }
    url.query_pairs().any(|(k, v)| {
        k == "v"
            && (6..=20).contains(&v.len())
            && v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    })
}

fn clean_opt_media(opt: &Option<String>) -> Option<String> {
    opt.as_deref()
        .map(str::trim)
        .filter(|s| is_allowed_media_url(s))
        .map(str::to_string)
}

/// Applies sanitized proxy metadata into `game` without overwriting existing user/local values.
pub fn apply_proxy_metadata(game: &mut GameRecord, resp: &ProxyMetadataResponse) {
    if let Some(modes) = resp.play_modes.as_deref() {
        super::play_modes::merge_into(game, modes, resp.max_local_players);
    }
    if game.box_art_path.is_none() {
        game.box_art_path = clean_opt_media(&resp.box_art_url);
    }
    if game.hero_path.is_none() {
        game.hero_path = clean_opt_media(&resp.hero_url);
    }
    if game.logo_path.is_none() {
        game.logo_path = clean_opt_media(&resp.logo_url);
    }
    if game.banner_path.is_none() {
        game.banner_path = clean_opt_media(&resp.banner_url);
    }
    if game.icon_path.is_none() {
        game.icon_path = clean_opt_media(&resp.icon_url);
    }
    if game.description.is_none() {
        game.description = resp
            .description
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
    }
    if game.developer.is_none() {
        game.developer = resp
            .developer
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
    }
    if game.release_year.is_none() {
        game.release_year = resp
            .release_year
            .as_deref()
            .map(str::trim)
            .filter(|s| s.len() == 4 && s.bytes().all(|b| b.is_ascii_digit()))
            .map(str::to_string);
    }
    if game.genres.is_empty() && !resp.genres.is_empty() {
        game.genres = resp
            .genres
            .iter()
            .map(|g| g.trim())
            .filter(|g| !g.is_empty())
            .take(8)
            .map(str::to_string)
            .collect();
    }
    if game.screenshots.is_empty() && !resp.screenshots.is_empty() {
        game.screenshots = resp
            .screenshots
            .iter()
            .map(|u| u.trim())
            .filter(|u| is_allowed_media_url(u))
            .take(8)
            .map(str::to_string)
            .collect();
    }
    if game.trailer_url.is_none() {
        if let Some(t) = resp.trailer_url.as_deref().map(str::trim) {
            if is_allowed_trailer_url(t) {
                game.trailer_url = Some(t.to_string());
            }
        }
    }
    if game.igdb_rating.is_none() {
        if let Some(r) = resp.igdb_rating {
            if (1..=100).contains(&r) {
                game.igdb_rating = Some(r);
            }
        }
    }
}

pub async fn fetch_proxy_metadata(
    client: &reqwest::Client,
    base_url: &str,
    game: &GameRecord,
    want_sgdb: bool,
    want_igdb: bool,
) -> Result<ProxyMetadataResponse> {
    let sources = match (want_sgdb, want_igdb) {
        (true, true) => "all",
        (true, false) => "sgdb",
        (false, true) => "igdb",
        (false, false) => return Ok(ProxyMetadataResponse::default()),
    };

    let title = clean_search_title(&game.title);
    let mut url = format!(
        "{}/v1/metadata?title={}&sources={}",
        base_url.trim_end_matches('/'),
        win_util::url_encode_component(&title),
        sources
    );
    if game.provider == GameProviderId::Steam {
        if let Ok(appid) = game.provider_game_id.parse::<u32>() {
            url.push_str(&format!("&steam_appid={appid}"));
        }
    }
    if !game.platform_id.trim().is_empty() {
        url.push_str(&format!(
            "&platform={}",
            win_util::url_encode_component(game.platform_id.trim())
        ));
    }

    let resp = client.get(&url).send().await?;
    if !resp.status().is_success() {
        return Err(anyhow!("Proxy metadata HTTP {}", resp.status()));
    }
    let degraded = resp
        .headers()
        .get("x-friendo-degraded")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("true"));
    let mut parsed = resp.json::<ProxyMetadataResponse>().await?;
    parsed.degraded = degraded;
    Ok(parsed)
}

pub async fn fetch_proxy_artwork(
    client: &reqwest::Client,
    base_url: &str,
    game: &GameRecord,
    slot: &str,
    query_override: Option<&str>,
    limit: usize,
) -> Result<Vec<ArtworkChoice>> {
    let query = query_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(clean_search_title)
        .unwrap_or_else(|| clean_search_title(&game.title));

    let safe_limit = limit.clamp(1, 24);
    let mut url = format!(
        "{}/v1/artwork?title={}&slot={}&limit={}",
        base_url.trim_end_matches('/'),
        win_util::url_encode_component(&query),
        win_util::url_encode_component(slot),
        safe_limit
    );
    if query_override.map(str::trim).unwrap_or("").is_empty() && game.provider == GameProviderId::Steam {
        if let Ok(appid) = game.provider_game_id.parse::<u32>() {
            url.push_str(&format!("&steam_appid={appid}"));
        }
    }
    if !game.platform_id.trim().is_empty() {
        url.push_str(&format!(
            "&platform={}",
            win_util::url_encode_component(game.platform_id.trim())
        ));
    }

    let resp = client.get(&url).send().await?;
    if !resp.status().is_success() {
        return Err(anyhow!("Proxy artwork HTTP {}", resp.status()));
    }
    let parsed: ProxyArtworkResponse = resp.json().await?;
    Ok(parsed
        .items
        .into_iter()
        .filter(|item| is_allowed_media_url(&item.url))
        .map(|mut item| {
            if !is_allowed_media_url(&item.thumb) {
                item.thumb = item.url.clone();
            }
            item
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_rom_tags_and_escapes_apicalypse() {
        assert_eq!(clean_search_title("Chrono Trigger (USA) [!].sfc"), "Chrono Trigger");
        assert_eq!(clean_search_title("Zelda (Europe) (En,Fr,De) (Rev 1).z64"), "Zelda");
        assert_eq!(clean_search_title("Control (Ultimate Edition)"), "Control (Ultimate Edition)");
        assert_eq!(clean_search_title("Resident Evil (Revelations)"), "Resident Evil (Revelations)");
        assert_eq!(clean_search_title("Super Mario World (USA) (Rev A).sfc"), "Super Mario World");
        assert_eq!(clean_search_title("Hollow Knight™"), "Hollow Knight");
        assert_eq!(
            escape_apicalypse_search("Halo\"; fields *; //"),
            "Halo fields * //"
        );
    }

    #[test]
    fn resolves_proxy_url_safely() {
        let mut s = ShellSettings::default();
        assert_eq!(
            resolve_proxy_base_url(&s).as_deref(),
            Some(DEFAULT_METADATA_PROXY_URL)
        );
        s.shared_metadata_proxy_url = "https://custom.workers.dev/".into();
        assert_eq!(
            resolve_proxy_base_url(&s).as_deref(),
            Some("https://custom.workers.dev")
        );
        // Non-HTTPS override falls back to default safe URL.
        s.shared_metadata_proxy_url = "http://insecure.local".into();
        assert_eq!(
            resolve_proxy_base_url(&s).as_deref(),
            Some(DEFAULT_METADATA_PROXY_URL)
        );
        s.shared_metadata_proxy_enabled = false;
        assert_eq!(resolve_proxy_base_url(&s), None);
    }

    #[test]
    fn applies_proxy_metadata_without_overwriting_and_sanitizes_urls() {
        let mut game = GameRecord {
            id: "emu:chrono".into(),
            title: "Chrono Trigger".into(),
            box_art_path: Some("C:\\custom\\cover.png".into()),
            ..Default::default()
        };
        let resp = ProxyMetadataResponse {
            title: "Chrono Trigger".into(),
            box_art_url: Some("https://cdn2.steamgriddb.com/grid/new.png".into()),
            hero_url: Some("https://cdn2.steamgriddb.com/hero/ok.png".into()),
            logo_url: Some("https://evil.example/bad.png".into()),
            banner_url: Some("https://cdn2.steamgriddb.com/grid/banner.png".into()),
            icon_url: Some("https://cdn2.steamgriddb.com/icon/ok.png".into()),
            description: Some("Time-travel RPG classic.".into()),
            developer: Some("Square".into()),
            release_year: Some("1995".into()),
            genres: vec!["RPG".into()],
            screenshots: vec![
                "https://images.igdb.com/igdb/image/upload/t_1080p/sc1.jpg".into(),
                "http://evil.example/x.jpg".into(),
            ],
            trailer_url: Some("https://www.youtube.com/watch?v=UAO2urG23S4".into()),
            igdb_rating: Some(94),
            ..Default::default()
        };
        apply_proxy_metadata(&mut game, &resp);
        // Existing custom cover is preserved!
        assert_eq!(game.box_art_path.as_deref(), Some("C:\\custom\\cover.png"));
        assert_eq!(game.hero_path.as_deref(), Some("https://cdn2.steamgriddb.com/hero/ok.png"));
        // Untrusted host rejected!
        assert_eq!(game.logo_path, None);
        assert_eq!(game.banner_path.as_deref(), Some("https://cdn2.steamgriddb.com/grid/banner.png"));
        assert_eq!(game.icon_path.as_deref(), Some("https://cdn2.steamgriddb.com/icon/ok.png"));
        assert_eq!(game.description.as_deref(), Some("Time-travel RPG classic."));
        assert_eq!(game.developer.as_deref(), Some("Square"));
        assert_eq!(game.release_year.as_deref(), Some("1995"));
        assert_eq!(game.genres, vec!["RPG"]);
        assert_eq!(game.screenshots, vec!["https://images.igdb.com/igdb/image/upload/t_1080p/sc1.jpg"]);
        assert_eq!(game.trailer_url.as_deref(), Some("https://www.youtube.com/watch?v=UAO2urG23S4"));
        assert_eq!(game.igdb_rating, Some(94));
    }

    #[tokio::test]
    #[ignore = "Calls live Cloudflare Worker proxy over HTTPS"]
    async fn live_keyless_worker_enriches_games_and_artwork() {
        let tmp = std::env::temp_dir().join(format!(
            "friendo-live-proxy-test-{}",
            chrono::Utc::now().timestamp_millis()
        ));
        let db = crate::db::Database::open(&tmp).unwrap();
        let vault = crate::vault::SecretVault::new(tmp.clone());
        // Confirm vault has ZERO personal keys!
        assert!(vault.list_keys().is_empty());

        let now = chrono::Utc::now().timestamp_millis();
        let games = vec![
            GameRecord {
                id: "steam:367520".into(),
                provider: GameProviderId::Steam,
                provider_game_id: "367520".into(),
                platform_id: "steam".into(),
                platform_label: "Steam".into(),
                title: "Hollow Knight".into(),
                sort_key: "hollow knight".into(),
                added_at: now,
                last_seen_at: now,
                ..Default::default()
            },
            GameRecord {
                id: "epic:hades".into(),
                provider: GameProviderId::Epic,
                provider_game_id: "hades".into(),
                platform_id: "epic".into(),
                platform_label: "Epic Games".into(),
                title: "Hades".into(),
                sort_key: "hades".into(),
                added_at: now,
                last_seen_at: now,
                ..Default::default()
            },
            GameRecord {
                id: "emu:chrono".into(),
                provider: GameProviderId::Emulator,
                provider_game_id: "snes:chrono".into(),
                platform_id: "snes".into(),
                platform_label: "SNES".into(),
                title: "Chrono Trigger (USA) [!].sfc".into(),
                sort_key: "chrono trigger".into(),
                added_at: now,
                last_seen_at: now,
                ..Default::default()
            },
        ];

        for g in &games {
            db.save_game_exact(g).unwrap();
        }

        // 1. Steam game (no personal keys) -> cover, hero, logo, banner, icon, rating, trailer, desc
        let hk = crate::scrapers::scrape_game_metadata(&db, &vault, "steam:367520")
            .await
            .unwrap();
        assert!(hk.box_art_path.is_some(), "Hollow Knight missing cover");
        assert!(hk.hero_path.is_some(), "Hollow Knight missing hero");
        assert!(hk.logo_path.is_some(), "Hollow Knight missing logo");
        assert!(hk.banner_path.is_some(), "Hollow Knight missing banner");
        assert!(hk.icon_path.is_some(), "Hollow Knight missing icon");
        assert!(hk.description.is_some(), "Hollow Knight missing description");
        assert!(hk.igdb_rating.is_some(), "Hollow Knight missing IGDB rating");
        assert!(hk.trailer_url.is_some(), "Hollow Knight missing trailer");

        // 2. Epic game (no personal keys) -> full SteamGridDB + IGDB enrichment
        let hades = crate::scrapers::scrape_game_metadata(&db, &vault, "epic:hades")
            .await
            .unwrap();
        assert!(hades.box_art_path.is_some(), "Hades missing cover");
        assert!(hades.hero_path.is_some(), "Hades missing hero");
        assert!(hades.logo_path.is_some(), "Hades missing logo");
        assert!(hades.description.is_some(), "Hades missing description");
        assert!(hades.developer.is_some(), "Hades missing developer");
        assert!(hades.igdb_rating.is_some(), "Hades missing IGDB rating");

        // 3. SNES ROM with noisy filename (no personal keys) -> cleaned & enriched
        let ct = crate::scrapers::scrape_game_metadata(&db, &vault, "emu:chrono")
            .await
            .unwrap();
        assert!(ct.box_art_path.is_some(), "Chrono Trigger missing cover");
        assert!(ct.hero_path.is_some(), "Chrono Trigger missing hero");
        assert!(ct.logo_path.is_some(), "Chrono Trigger missing logo");
        assert!(ct.banner_path.is_some(), "Chrono Trigger missing banner");
        assert_eq!(ct.release_year.as_deref(), Some("1995"));
        assert!(ct.igdb_rating.unwrap_or(0) >= 85);

        // 4. Online artwork picker gallery returns multiple selectable choices (SteamGridDB + IGDB)
        let choices = crate::scrapers::search_game_artwork(
            &db,
            &vault,
            "emu:chrono",
            "hero",
            None,
            Some(8),
        )
        .await
        .unwrap();
        assert!(choices.len() >= 3, "Expected >=3 hero artwork options, got {}", choices.len());
        assert!(
            choices.iter().any(|c| c.source == "steamgriddb"),
            "Expected steamgriddb option"
        );
        assert!(
            choices.iter().any(|c| c.source == "igdb"),
            "Expected igdb official option"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn strips_bare_trailing_version_without_breaking_roman_numerals() {
        assert_eq!(clean_search_title("MONOPOLY v1.0"), "MONOPOLY");
        assert_eq!(clean_search_title("Super Game v1.2.3"), "Super Game");
        assert_eq!(clean_search_title("Grand Theft Auto V"), "Grand Theft Auto V");
        assert_eq!(clean_search_title("Civilization V"), "Civilization V");
        assert_eq!(clean_search_title("Danganronpa V3"), "Danganronpa V3");
        assert_eq!(clean_search_title("Custom Robo V2"), "Custom Robo V2");
    }

}
