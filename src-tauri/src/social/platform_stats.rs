//! Playtime and achievements of Steam, Xbox and Nintendo, read from the user's Friendo Voice
//! profile (`GET /voz/perfis/{id}/platform-games`), the same data the Friendo Voice app shows.
//! Games the platforms do not know (emulators other than Switch, Epic, manual) keep the
//! launcher's own count.

use crate::models::{GameProviderId, GameRecord};
use anyhow::{bail, Context, Result};
use regex::Regex;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::OnceLock;

pub const PROVIDERS: [&str; 3] = ["steam", "xbox", "nintendo"];

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct PlatformAchievements {
    #[serde(default)]
    pub earned: Option<f64>,
    #[serde(default)]
    pub total: Option<f64>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct PlatformGame {
    pub provider: String,
    pub external_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub total_ms: Option<f64>,
    #[serde(default)]
    pub recent_ms: Option<f64>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub last_played_at: Option<f64>,
    #[serde(default)]
    pub achievements: Option<PlatformAchievements>,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct LibrarySummary {
    pub total_ms: u64,
    pub played: usize,
    pub recent_ms: u64,
    pub achievements_earned: u64,
    pub achievements_total: u64,
}

#[derive(Default, Clone, Serialize)]
pub struct Library {
    pub items: Vec<PlatformGame>,
    pub total: usize,
    pub summary: Option<LibrarySummary>,
}

#[derive(Deserialize)]
struct Page {
    #[serde(default)]
    summary: Option<LibrarySummary>,
    #[serde(default)]
    total: usize,
    #[serde(default)]
    items: Vec<PlatformGame>,
    #[serde(default)]
    next_offset: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformSyncReport {
    pub fetched: usize,
    pub matched: usize,
    pub providers: Vec<String>,
    pub error: Option<String>,
}

fn base_url(media_url: &str) -> String {
    let b = media_url.trim().trim_end_matches('/');
    if b.is_empty() {
        super::friendo_voice::DEFAULT_FRIENDO_VOZ_BASE.to_string()
    } else {
        b.to_string()
    }
}

/// Asks the server to refresh each provider (it answers 202 and works in the background).
pub async fn request_sync(http: &Client, media_url: &str, token: &str) {
    let base = base_url(media_url);
    if base.is_empty() {
        return;
    }
    for p in PROVIDERS {
        let _ = http
            .post(format!("{base}/voz/perfis/@me/platforms/{p}/sync"))
            .header("Authorization", token)
            .json(&serde_json::json!({}))
            .send()
            .await;
    }
}

/// Every platform game of the profile, all providers, paged by 100.
pub async fn fetch_platform_games(
    http: &Client,
    media_url: &str,
    token: &str,
    user_id: &str,
) -> Result<Library> {
    let base = base_url(media_url);
    if base.is_empty() {
        bail!("{}", crate::i18n::msg("err.social.voice_not_configured"));
    }
    let mut out = Library::default();
    let mut offset = 0u64;
    for _ in 0..30 {
        let url = format!(
            "{base}/voz/perfis/{user_id}/platform-games?offset={offset}&limit=100&sort=playtime"
        );
        let res = http
            .get(&url)
            .header("Authorization", token)
            .send()
            .await
            .context("falha ao consultar os jogos das plataformas no Friendo Voice")?;
        if !res.status().is_success() {
            bail!("Friendo Voice recusou platform-games (HTTP {})", res.status());
        }
        let page: Page = res.json().await.context("resposta inválida de platform-games")?;
        if offset == 0 {
            out.total = page.total;
            out.summary = page.summary;
        }
        out.items.extend(page.items);
        match page.next_offset {
            Some(n) if n > offset => offset = n,
            _ => break,
        }
    }
    out.total = out.total.max(out.items.len());
    Ok(out)
}

/// Lowercase letters and digits only: "DRAGON BALL FighterZ™" == "dragonballfighterz".
pub fn normalize_title(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// Switch title id found in the ROM file name (`[0100A1C00359C000]`), as the base game id.
pub fn switch_title_id(game: &GameRecord) -> Option<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"(?i)\b(01[0-9a-f]{14})\b").unwrap());
    let mut hay: Vec<&str> = Vec::new();
    if let Some(p) = &game.executable_path {
        hay.push(p);
    }
    if let Some(p) = &game.launch_args {
        hay.push(p);
    }
    if let Some(p) = &game.title_id {
        hay.push(p);
    }
    hay.extend(game.disc_paths.iter().map(|s| s.as_str()));
    hay.push(&game.provider_game_id);
    for h in hay {
        if let Some(c) = re.captures(h) {
            let id = c[1].to_lowercase();
            // Updates end in 800 and DLC in other suffixes: the base game ends in 000.
            return Some(format!("{}000", &id[..13]));
        }
    }
    None
}

pub(super) fn key_for(game: &GameRecord) -> Vec<(String, String)> {
    let mut keys = Vec::new();
    match game.provider {
        GameProviderId::Steam => keys.push(("steam".into(), game.provider_game_id.clone())),
        GameProviderId::Xbox => {
            if let Some(t) = &game.title_id {
                keys.push(("xbox".into(), t.trim().to_string()));
            }
            keys.push(("xbox#name".into(), normalize_title(&game.title)));
        }
        GameProviderId::Emulator if game.platform_id == "switch" => {
            if let Some(t) = switch_title_id(game) {
                keys.push(("nintendo".into(), t));
            }
            keys.push(("nintendo#name".into(), normalize_title(&game.title)));
        }
        _ => {}
    }
    keys
}

/// Copies the platform numbers onto the matching games. Returns how many games matched.
/// A game that was matched before and is no longer in the profile keeps its last values.
pub fn apply_platform_games(games: &mut [GameRecord], items: &[PlatformGame], now_ms: i64) -> usize {
    let mut index: HashMap<(String, String), &PlatformGame> = HashMap::new();
    for it in items {
        let provider = it.provider.as_str();
        index.insert((provider.to_string(), it.external_id.trim().to_lowercase()), it);
        if provider == "xbox" || provider == "nintendo" {
            let name = normalize_title(&it.name);
            if !name.is_empty() {
                index.entry((format!("{provider}#name"), name)).or_insert(it);
            }
        }
    }
    let mut matched = 0;
    for g in games.iter_mut() {
        let hit = key_for(g)
            .into_iter()
            .filter(|(_, v)| !v.is_empty())
            .find_map(|(p, v)| index.get(&(p, v.to_lowercase())).copied());
        let Some(it) = hit else { continue };
        matched += 1;
        g.platform_provider = Some(it.provider.clone());
        g.platform_play_time_ms = it.total_ms.filter(|v| *v > 0.0).map(|v| v as u64).unwrap_or(0);
        g.platform_last_played_at = it.last_played_at.filter(|v| *v > 0.0).map(|v| v as i64);
        let ach = it.achievements.clone().unwrap_or_default();
        g.platform_achievements_earned = ach.earned.map(|v| v as u32);
        g.platform_achievements_total = ach.total.filter(|v| *v > 0.0).map(|v| v as u32);
        g.platform_synced_at = Some(now_ms);
    }
    matched
}

/// Body of `POST /voz/perfis/@me/sessions` for a game the platforms cannot see (an emulated
/// ROM). Steam and Xbox count their own games, and the Friendo Voice app measures PC games, so
/// only emulator sessions are sent: sending the others would count them twice.
pub fn session_body(game: &GameRecord, recap: &crate::models::SessionRecap) -> Option<serde_json::Value> {
    if game.provider != GameProviderId::Emulator || recap.ended_at <= recap.started_at {
        return None;
    }
    let sid: String = format!("launcher_{}", recap.session_id)
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .take(128)
        .collect();
    let name: String = recap.game_title.chars().take(100).collect();
    let key: String = format!("launcher:{}:{}", game.platform_id, normalize_title(&recap.game_title))
        .chars()
        .take(200)
        .collect();
    let span = (recap.ended_at - recap.started_at) as u64;
    Some(serde_json::json!({
        "session_id": sid,
        "game_key": key,
        "name": name,
        "started_at": recap.started_at,
        "observed_until": recap.ended_at,
        "ended_at": recap.ended_at,
        "active_ms": recap.duration_ms.min(span),
        "sequence": 1,
    }))
}

pub async fn post_session(http: &Client, media_url: &str, token: &str, body: &serde_json::Value) -> Result<()> {
    let base = base_url(media_url);
    if base.is_empty() {
        bail!("{}", crate::i18n::msg("err.social.voice_not_configured"));
    }
    let res = http
        .post(format!("{base}/voz/perfis/@me/sessions"))
        .header("Authorization", token)
        .json(body)
        .send()
        .await
        .context("falha ao enviar a sessão ao Friendo Voice")?;
    if !res.status().is_success() {
        bail!(
            "{}",
            crate::i18n::msg_params(
                "err.social.http_error",
                serde_json::json!({ "status": res.status().as_u16() })
            )
        );
    }
    Ok(())
}

/// Time shown in the interface: the larger of the platform's and the launcher's count.
pub fn effective_play_time_ms(game: &GameRecord) -> u64 {
    game.play_time_ms.max(game.platform_play_time_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(provider: GameProviderId, pid: &str, title: &str) -> GameRecord {
        GameRecord {
            id: format!("{pid}-{title}"),
            provider,
            provider_game_id: pid.into(),
            title: title.into(),
            ..Default::default()
        }
    }

    fn item(provider: &str, id: &str, name: &str, ms: Option<f64>, ach: Option<(f64, f64)>) -> PlatformGame {
        PlatformGame {
            provider: provider.into(),
            external_id: id.into(),
            name: name.into(),
            total_ms: ms,
            recent_ms: None,
            icon: None,
            last_played_at: Some(1_765_000_000_000.0),
            achievements: ach.map(|(e, t)| PlatformAchievements { earned: Some(e), total: Some(t) }),
        }
    }

    #[test]
    fn matches_steam_by_appid_xbox_by_name_and_switch_by_title_id() {
        let mut sw = game(GameProviderId::Emulator, "rom-towerfall", "TowerFall");
        sw.platform_id = "switch".into();
        sw.executable_path = Some(r"E:\ROMS Switch\TowerFall [NSP]\TowerFall [0100A1C00359C800][v262144].nsp".into());
        let mut games = vec![
            game(GameProviderId::Steam, "678950", "DRAGON BALL FighterZ"),
            game(GameProviderId::Xbox, "9NBLGGH4R315", "Forza Horizon 6"),
            sw,
            game(GameProviderId::Epic, "fortnite", "Fortnite"),
        ];
        games[0].play_time_ms = 5_000;
        let items = vec![
            item("steam", "678950", "DRAGON BALL FighterZ", Some(36_000_000.0), Some((12.0, 42.0))),
            item("xbox", "1234567890", "Forza Horizon 6™", None, Some((3.0, 50.0))),
            item("nintendo", "0100a1c00359c000", "TowerFall", Some(7_200_000.0), None),
        ];
        let n = apply_platform_games(&mut games, &items, 42);
        assert_eq!(n, 3);
        assert_eq!(games[0].platform_play_time_ms, 36_000_000);
        assert_eq!(games[0].platform_achievements_earned, Some(12));
        assert_eq!(games[0].platform_achievements_total, Some(42));
        assert_eq!(effective_play_time_ms(&games[0]), 36_000_000);
        assert_eq!(games[1].platform_provider.as_deref(), Some("xbox"));
        assert_eq!(games[1].platform_play_time_ms, 0, "Xbox não informa tempo");
        assert_eq!(games[2].platform_play_time_ms, 7_200_000);
        assert_eq!(games[3].platform_synced_at, None, "Epic segue com o tempo local");
    }

    #[test]
    fn only_emulator_sessions_go_to_friendo_voice() {
        let recap = crate::models::SessionRecap {
            session_id: "abc:1".into(),
            game_id: "g".into(),
            game_title: "TowerFall".into(),
            platform_label: "Switch".into(),
            hero_path: None,
            box_art_path: None,
            started_at: 1_000,
            ended_at: 61_000,
            duration_ms: 90_000,
            total_play_time_ms: 0,
            trophies_earned: vec![],
            new_screenshots: vec![],
            missed_alerts_count: 0,
            resume_music_timestamp_sec: None,
        };
        let mut rom = game(GameProviderId::Emulator, "rom", "TowerFall");
        rom.platform_id = "switch".into();
        let body = session_body(&rom, &recap).expect("emulador vai");
        assert_eq!(body["session_id"], "launcher_abc_1");
        assert_eq!(body["game_key"], "launcher:switch:towerfall");
        assert_eq!(body["active_ms"], 60_000, "nunca maior que a janela observada");
        assert!(session_body(&game(GameProviderId::Steam, "1", "X"), &recap).is_none());
    }

    #[test]
    fn local_time_wins_when_larger() {
        let mut g = game(GameProviderId::Steam, "1", "X");
        g.play_time_ms = 10_000;
        g.platform_play_time_ms = 2_000;
        assert_eq!(effective_play_time_ms(&g), 10_000);
    }

    #[test]
    fn switch_title_id_uses_the_base_game() {
        let mut g = game(GameProviderId::Emulator, "x", "Mario Party");
        g.executable_path = Some(r"E:\x\Super Mario Party Jamboree [0100965017338800][v1].nsp".into());
        assert_eq!(switch_title_id(&g).as_deref(), Some("0100965017338000"));
    }
}

#[cfg(test)]
mod live_tests {
    /// Só sob pedido: lê (GET, sem gravar nada) o perfil do Friendo Voice com o token salvo
    /// pelo launcher e mostra quantos jogos da biblioteca casam.
    #[test]
    #[ignore]
    fn live_platform_games_match_library() {
        let dir = crate::app_data_dir();
        let vault = crate::vault::SecretVault::new(dir.clone());
        let db = crate::db::Database::open(&dir).expect("db");
        let settings = db.get_settings();
        let fv = crate::social::friendo_voice::FriendoVoiceManager::new().expect("fv");
        let Some(token) = fv.load_token(&vault) else {
            println!("SEM TOKEN: Friendo Voice não conectado no launcher");
            return;
        };
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let me = fv.get_me(&settings.friendo_voice_api_url, &token).await.expect("me");
            let http = reqwest::Client::new();
            let items = super::fetch_platform_games(&http, &settings.friendo_voice_media_url, &token, &me.id)
                .await
                .expect("platform-games").items;
            let mut by: std::collections::BTreeMap<String, usize> = Default::default();
            for i in &items {
                *by.entry(i.provider.clone()).or_default() += 1;
            }
            println!("FETCHED {} {:?}", items.len(), by);
            let mut games = db.list_games().unwrap();
            let n = super::apply_platform_games(&mut games, &items, 1);
            println!("MATCHED {n} of {} library games", games.len());
            let mut hits: Vec<_> = games.iter().filter(|g| g.platform_synced_at.is_some()).collect();
            hits.sort_by_key(|g| std::cmp::Reverse(g.platform_play_time_ms));
            for g in hits.iter().take(8) {
                println!(
                    "  {} [{}] {}h ach {:?}/{:?}",
                    g.title,
                    g.platform_provider.as_deref().unwrap_or(""),
                    g.platform_play_time_ms / 3_600_000,
                    g.platform_achievements_earned,
                    g.platform_achievements_total
                );
            }
        });
    }
}
