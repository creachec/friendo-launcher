pub mod rcheevos_hash;

use crate::db::Database;
use crate::models::{
    AchievementRecord, GameAchievementsSummary, GameProviderId, GameRecord, RaFriendComparison,
    ShellSettings,
};
use crate::providers::{steam, win_util};
use crate::vault::SecretVault;
use anyhow::Result;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::Duration;

#[allow(dead_code)]
#[derive(Debug, Clone)]
enum BvdfVal {
    Map(HashMap<String, BvdfVal>),
    Str(String),
    Int(u32),
    Float(f32),
    Uint64(u64),
}

impl BvdfVal {
    fn as_map(&self) -> Option<&HashMap<String, BvdfVal>> {
        match self {
            BvdfVal::Map(m) => Some(m),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            BvdfVal::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    fn as_u32(&self) -> Option<u32> {
        match self {
            BvdfVal::Int(n) => Some(*n),
            BvdfVal::Str(s) => s.trim().parse::<u32>().ok(),
            _ => None,
        }
    }
}

fn bvdf_get_ci<'a>(map: &'a HashMap<String, BvdfVal>, key: &str) -> Option<&'a BvdfVal> {
    if let Some(v) = map.get(key) {
        return Some(v);
    }
    for (k, v) in map {
        if k.eq_ignore_ascii_case(key) {
            return Some(v);
        }
    }
    None
}

fn parse_binary_vdf_root(bytes: &[u8]) -> HashMap<String, BvdfVal> {
    let mut pos = 0usize;
    parse_bvdf_map(bytes, &mut pos, 0)
}

fn parse_bvdf_map(bytes: &[u8], pos: &mut usize, depth: u8) -> HashMap<String, BvdfVal> {
    let mut map = HashMap::new();
    if depth > 16 {
        return map;
    }
    while *pos < bytes.len() {
        let tag = bytes[*pos];
        *pos += 1;
        if tag == 0x08 {
            break;
        }
        let Some(key) = read_cstr(bytes, pos) else {
            break;
        };
        match tag {
            0x00 => {
                let child = parse_bvdf_map(bytes, pos, depth + 1);
                map.insert(key, BvdfVal::Map(child));
            }
            0x01 => {
                let Some(s) = read_cstr(bytes, pos) else {
                    break;
                };
                map.insert(key, BvdfVal::Str(s));
            }
            0x02 | 0x04 | 0x06 => {
                if *pos + 4 > bytes.len() {
                    break;
                }
                let n = u32::from_le_bytes([
                    bytes[*pos],
                    bytes[*pos + 1],
                    bytes[*pos + 2],
                    bytes[*pos + 3],
                ]);
                *pos += 4;
                map.insert(key, BvdfVal::Int(n));
            }
            0x03 => {
                if *pos + 4 > bytes.len() {
                    break;
                }
                let f = f32::from_le_bytes([
                    bytes[*pos],
                    bytes[*pos + 1],
                    bytes[*pos + 2],
                    bytes[*pos + 3],
                ]);
                *pos += 4;
                map.insert(key, BvdfVal::Float(f));
            }
            0x05 => {
                let mut u16s = Vec::new();
                while *pos + 1 < bytes.len() {
                    let ch = u16::from_le_bytes([bytes[*pos], bytes[*pos + 1]]);
                    *pos += 2;
                    if ch == 0 {
                        break;
                    }
                    u16s.push(ch);
                }
                map.insert(key, BvdfVal::Str(String::from_utf16_lossy(&u16s)));
            }
            0x07 | 0x0A => {
                if *pos + 8 > bytes.len() {
                    break;
                }
                let n = u64::from_le_bytes([
                    bytes[*pos],
                    bytes[*pos + 1],
                    bytes[*pos + 2],
                    bytes[*pos + 3],
                    bytes[*pos + 4],
                    bytes[*pos + 5],
                    bytes[*pos + 6],
                    bytes[*pos + 7],
                ]);
                *pos += 8;
                map.insert(key, BvdfVal::Uint64(n));
            }
            _ => break,
        }
    }
    map
}

fn read_cstr(bytes: &[u8], pos: &mut usize) -> Option<String> {
    if *pos >= bytes.len() {
        return None;
    }
    let start = *pos;
    while *pos < bytes.len() && bytes[*pos] != 0 {
        *pos += 1;
    }
    let s = String::from_utf8_lossy(&bytes[start..*pos]).into_owned();
    if *pos < bytes.len() {
        *pos += 1;
    }
    Some(s)
}

fn pick_localized_text(val: Option<&BvdfVal>, locale: &str) -> String {
    match val {
        Some(BvdfVal::Str(s)) => s.trim().to_string(),
        Some(BvdfVal::Map(m)) => {
            let order = if crate::i18n::is_english(locale) {
                ["english", "brazilian", "portuguese"]
            } else {
                ["brazilian", "portuguese", "english"]
            };
            for lang in order {
                if let Some(s) = bvdf_get_ci(m, lang).and_then(|v| v.as_str()) {
                    if !s.trim().is_empty() {
                        return s.trim().to_string();
                    }
                }
            }
            for v in m.values() {
                if let Some(s) = v.as_str() {
                    if !s.trim().is_empty() {
                        return s.trim().to_string();
                    }
                }
            }
            String::new()
        }
        _ => String::new(),
    }
}

/// Parses Steam's local binary VDF achievement files (`UserGameStatsSchema_<appid>.bin` +
/// `UserGameStats_<uid>_<appid>.bin`), working 100% offline with real unlock states & timestamps!
pub fn parse_steam_local_achievements(
    steam_path: &Path,
    account_id: u32,
    appid: u32,
    game_id: &str,
    game_title: &str,
    locale: &str,
) -> Result<Vec<AchievementRecord>> {
    let stats_dir = steam_path.join("appcache").join("stats");
    let schema_path = stats_dir.join(format!("UserGameStatsSchema_{appid}.bin"));
    if !schema_path.is_file() {
        return Ok(Vec::new());
    }
    let schema_bytes = fs::read(&schema_path)?;
    let user_path = stats_dir.join(format!("UserGameStats_{account_id}_{appid}.bin"));
    let user_bytes = fs::read(&user_path).ok();

    Ok(parse_steam_stats_buffers(
        &schema_bytes,
        user_bytes.as_deref(),
        appid,
        game_id,
        game_title,
        locale,
    ))
}

/// Pure buffer parser for Steam binary VDF `UserGameStatsSchema` + `UserGameStats` (unit-testable!).
pub fn parse_steam_stats_buffers(
    schema_bytes: &[u8],
    user_stats_bytes: Option<&[u8]>,
    appid: u32,
    game_id: &str,
    game_title: &str,
    locale: &str,
) -> Vec<AchievementRecord> {
    let schema_root = parse_binary_vdf_root(schema_bytes);
    let user_root = user_stats_bytes.map(parse_binary_vdf_root);

    // User stats live under `cache -> <stat_id> -> { data: u32, AchievementTimes: { <bit>: u32 } }`
    let user_cache = user_root.as_ref().and_then(|r| {
        bvdf_get_ci(r, "cache")
            .and_then(|v| v.as_map())
            .or_else(|| r.values().next().and_then(|v| v.as_map()))
    });

    // Schema lives under `<appid> -> stats -> <stat_id> -> { type, bits: { <bit>: ... } }`
    let app_str = appid.to_string();
    let app_section = bvdf_get_ci(&schema_root, &app_str)
        .and_then(|v| v.as_map())
        .or_else(|| schema_root.values().next().and_then(|v| v.as_map()));
    let Some(stats_map) = app_section
        .and_then(|a| bvdf_get_ci(a, "stats"))
        .and_then(|v| v.as_map())
    else {
        return Vec::new();
    };

    let mut out = Vec::new();
    let mut stat_keys: Vec<(&String, &BvdfVal)> = stats_map.iter().collect();
    stat_keys.sort_by_key(|(k, _)| k.parse::<u32>().unwrap_or(u32::MAX));

    for (stat_id, stat_val) in stat_keys {
        let Some(stat_obj) = stat_val.as_map() else {
            continue;
        };
        let is_ach = match bvdf_get_ci(stat_obj, "type") {
            Some(BvdfVal::Str(s)) => s.eq_ignore_ascii_case("ACHIEVEMENTS"),
            Some(BvdfVal::Int(4)) => true,
            _ => false,
        };
        if !is_ach {
            continue;
        }
        let Some(bits_map) = bvdf_get_ci(stat_obj, "bits").and_then(|v| v.as_map()) else {
            continue;
        };

        // Read bitmask & unlock timestamps for this stat_id from user stats
        let user_stat_obj = user_cache
            .and_then(|c| bvdf_get_ci(c, stat_id))
            .and_then(|v| v.as_map());
        let bitmask = user_stat_obj
            .and_then(|u| bvdf_get_ci(u, "data"))
            .and_then(|v| v.as_u32())
            .unwrap_or(0);
        let times_map = user_stat_obj
            .and_then(|u| bvdf_get_ci(u, "AchievementTimes"))
            .and_then(|v| v.as_map());

        let mut bit_entries: Vec<(&String, &BvdfVal)> = bits_map.iter().collect();
        bit_entries.sort_by_key(|(k, _)| k.parse::<u32>().unwrap_or(u32::MAX));

        for (bit_key, bit_val) in bit_entries {
            let Ok(bit_idx) = bit_key.parse::<u32>() else {
                continue;
            };
            let Some(bit_obj) = bit_val.as_map() else {
                continue;
            };
            let api_name = bvdf_get_ci(bit_obj, "name")
                .and_then(|v| v.as_str())
                .unwrap_or(bit_key)
                .to_string();
            let display = bvdf_get_ci(bit_obj, "display").and_then(|v| v.as_map());

            let title = display
                .map(|d| pick_localized_text(bvdf_get_ci(d, "name"), locale))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| api_name.clone());
            let description = display
                .map(|d| pick_localized_text(bvdf_get_ci(d, "desc"), locale))
                .unwrap_or_default();

            let icon = display
                .and_then(|d| bvdf_get_ci(d, "icon"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .map(|f| {
                    format!(
                        "https://steamcdn-a.akamaihd.net/steamcommunity/public/images/apps/{appid}/{f}"
                    )
                });
            let icon_gray = display
                .and_then(|d| bvdf_get_ci(d, "icon_gray"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .map(|f| {
                    format!(
                        "https://steamcdn-a.akamaihd.net/steamcommunity/public/images/apps/{appid}/{f}"
                    )
                });

            let unlocked_by_mask = bit_idx < 32 && ((bitmask >> bit_idx) & 1) != 0;
            let unlock_ts = times_map
                .and_then(|tm| bvdf_get_ci(tm, bit_key))
                .and_then(|v| v.as_u32())
                .filter(|&secs| secs > 0)
                .map(|secs| i64::from(secs) * 1000);
            let unlocked = unlocked_by_mask || unlock_ts.is_some();

            out.push(AchievementRecord {
                id: format!("steam:{appid}:{api_name}"),
                game_id: game_id.to_string(),
                game_title: game_title.to_string(),
                provider: "steam".into(),
                title,
                description,
                icon_url: icon,
                icon_locked_url: icon_gray,
                points: 10,
                rarity_pct: None,
                unlocked,
                hardcore: false,
                unlocked_at: unlock_ts,
            });
        }
    }

    out
}

/// Optional Steam Web API enrichment (`GetPlayerAchievements` + keyless global rarity percentages).
async fn enrich_steam_achievements_web(
    vault: &SecretVault,
    steam_id64: Option<u64>,
    appid: u32,
    game: &GameRecord,
    locale: &str,
    records: &mut Vec<AchievementRecord>,
) {
    let Ok(client) = reqwest::Client::builder()
        .user_agent("FriendoLauncher/1.0")
        .timeout(Duration::from_secs(10))
        .build()
    else {
        return;
    };

    // 1. Keyless global rarity percentages (`GetGlobalAchievementPercentagesForApp`)
    let pct_url = format!(
        "https://api.steampowered.com/ISteamUserStats/GetGlobalAchievementPercentagesForApp/v0002/?gameid={appid}"
    );
    let mut rarity_map: HashMap<String, f32> = HashMap::new();
    if let Ok(resp) = client.get(&pct_url).send().await {
        if resp.status().is_success() {
            if let Ok(json) = resp.json::<serde_json::Value>().await {
                if let Some(arr) = json
                    .pointer("/achievementpercentages/achievements")
                    .and_then(|v| v.as_array())
                {
                    for item in arr {
                        if let (Some(name), Some(pct)) = (
                            item.get("name").and_then(|v| v.as_str()),
                            item.get("percent").and_then(|v| v.as_f64()),
                        ) {
                            rarity_map.insert(name.to_lowercase(), pct as f32);
                        }
                    }
                }
            }
        }
    }

    for rec in records.iter_mut() {
        if let Some(api_name) = rec.id.strip_prefix(&format!("steam:{appid}:")) {
            if let Some(&pct) = rarity_map.get(&api_name.to_lowercase()) {
                rec.rarity_pct = Some(pct);
            }
        }
    }

    // 2. Authenticated `GetPlayerAchievements` when user configured `steam_api_key`
    let api_key = vault.get_secret("steam_api_key").ok().flatten();
    let sid64 = steam_id64.or_else(|| {
        vault
            .get_secret("steam_id64")
            .ok()
            .flatten()
            .and_then(|s| s.trim().parse::<u64>().ok())
    });

    if let (Some(key), Some(sid)) = (api_key, sid64) {
        let langs = if crate::i18n::is_english(locale) {
            ["english", "brazilian"]
        } else {
            ["brazilian", "english"]
        };
        let mut fetched_arr: Option<Vec<serde_json::Value>> = None;
        for lang in langs {
            let url = format!(
                "https://api.steampowered.com/ISteamUserStats/GetPlayerAchievements/v0001/?appid={appid}&key={}&steamid={sid}&l={lang}",
                win_util::url_encode_component(&key)
            );
            if let Ok(resp) = client.get(&url).send().await {
                if resp.status().is_success() {
                    if let Ok(json) = resp.json::<serde_json::Value>().await {
                        if let Some(arr) = json
                            .pointer("/playerstats/achievements")
                            .and_then(|v| v.as_array())
                        {
                            if !arr.is_empty() {
                                fetched_arr = Some(arr.clone());
                                break;
                            }
                        }
                    }
                }
            }
        }
        if let Some(arr) = fetched_arr {
            let mut by_id: HashMap<String, usize> = records
                .iter()
                .enumerate()
                .map(|(i, r)| (r.id.to_lowercase(), i))
                .collect();

            for item in &arr {
                let Some(apiname) = item.get("apiname").and_then(|v| v.as_str()) else {
                    continue;
                };
                let achieved =
                    item.get("achieved").and_then(|v| v.as_u64()).unwrap_or(0) != 0;
                let unlock_time = item
                    .get("unlocktime")
                    .and_then(|v| v.as_i64())
                    .filter(|&t| t > 0)
                    .map(|t| t * 1000);
                let full_id = format!("steam:{appid}:{apiname}");
                if let Some(&idx) = by_id.get(&full_id.to_lowercase()) {
                    records[idx].unlocked = records[idx].unlocked || achieved;
                    if records[idx].unlocked_at.is_none() {
                        records[idx].unlocked_at = unlock_time;
                    }
                } else {
                    let name = item
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or(apiname)
                        .to_string();
                    let desc = item
                        .get("description")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    by_id.insert(full_id.to_lowercase(), records.len());
                    records.push(AchievementRecord {
                        id: full_id,
                        game_id: game.id.clone(),
                        game_title: game.title.clone(),
                        provider: "steam".into(),
                        title: name,
                        description: desc,
                        icon_url: None,
                        icon_locked_url: None,
                        points: 10,
                        rarity_pct: rarity_map.get(&apiname.to_lowercase()).copied(),
                        unlocked: achieved,
                        hardcore: false,
                        unlocked_at: unlock_time,
                    });
                }
            }
        }
    }
}

/// Resolves a RetroAchievements `GameID` from a ROM's `rcheevos` MD5 hash.
pub async fn resolve_ra_game_id(rom_hash: &str) -> Result<Option<u64>> {
    let url = format!(
        "https://retroachievements.org/dorequest.php?r=gameid&m={}",
        win_util::url_encode_component(rom_hash)
    );
    let client = reqwest::Client::builder()
        .user_agent("FriendoLauncher/1.0")
        .timeout(Duration::from_secs(10))
        .build()?;
    let resp = client.get(&url).send().await.map_err(reqwest::Error::without_url)?;
    if !resp.status().is_success() {
        return Ok(None);
    }
    let json: serde_json::Value = resp.json().await.map_err(reqwest::Error::without_url)?;
    let gid = json.get("GameID").and_then(|v| v.as_u64()).filter(|&id| id > 0);
    Ok(gid)
}

/// Fetches game achievement definitions and user unlock progress from RetroAchievements Web API.
pub async fn fetch_ra_game_progress(
    username: &str,
    api_key: &str,
    ra_game_id: u64,
    game: &GameRecord,
) -> Result<Vec<AchievementRecord>> {
    let url = format!(
        "https://retroachievements.org/API/API_GetGameInfoAndUserProgress.php?z={}&y={}&u={}&g={}",
        win_util::url_encode_component(username),
        win_util::url_encode_component(api_key),
        win_util::url_encode_component(username),
        ra_game_id
    );
    let client = reqwest::Client::builder()
        .user_agent("FriendoLauncher/1.0")
        .timeout(Duration::from_secs(12))
        .build()?;
    let resp = client.get(&url).send().await.map_err(reqwest::Error::without_url)?;
    if !resp.status().is_success() {
        return Ok(Vec::new());
    }
    let json: serde_json::Value = resp.json().await.map_err(reqwest::Error::without_url)?;
    let total_players = json
        .get("NumDistinctPlayersCasual")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);

    let mut out = Vec::new();
    if let Some(ach_map) = json.get("Achievements").and_then(|v| v.as_object()) {
        for (aid, item) in ach_map {
            let title = item
                .get("Title")
                .and_then(|v| v.as_str())
                .unwrap_or("Achievement")
                .to_string();
            let description = item
                .get("Description")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let points = item.get("Points").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            let badge = item.get("BadgeName").and_then(|v| v.as_str());
            let icon_url =
                badge.map(|b| format!("https://media.retroachievements.org/Badge/{b}.png"));
            let icon_locked_url =
                badge.map(|b| format!("https://media.retroachievements.org/Badge/{b}_lock.png"));

            let date_hc = item
                .get("DateEarnedHardcore")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty());
            let date_soft = item
                .get("DateEarned")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty());

            let hardcore = date_hc.is_some();
            let unlocked = hardcore || date_soft.is_some();
            let unlocked_at = date_hc.or(date_soft).and_then(parse_ra_datetime_ms);

            let num_awarded = item.get("NumAwarded").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let rarity_pct = if total_players > 0.0 {
                Some(((num_awarded / total_players) * 100.0).clamp(0.0, 100.0) as f32)
            } else {
                None
            };

            out.push(AchievementRecord {
                id: format!("ra:{ra_game_id}:{aid}"),
                game_id: game.id.clone(),
                game_title: game.title.clone(),
                provider: "retroachievements".into(),
                title,
                description,
                icon_url,
                icon_locked_url,
                points,
                rarity_pct,
                unlocked,
                hardcore,
                unlocked_at,
            });
        }
    }

    Ok(out)
}

/// Fetches RetroAchievements user summary (`API_GetUserSummary.php`).
pub async fn fetch_ra_user_summary(username: &str, api_key: &str) -> Result<serde_json::Value> {
    let url = format!(
        "https://retroachievements.org/API/API_GetUserSummary.php?z={}&y={}&u={}&g=5&a=5",
        win_util::url_encode_component(username),
        win_util::url_encode_component(api_key),
        win_util::url_encode_component(username),
    );
    let client = reqwest::Client::builder()
        .user_agent("FriendoLauncher/1.0")
        .timeout(Duration::from_secs(10))
        .build()?;
    let resp = client.get(&url).send().await.map_err(reqwest::Error::without_url)?;
    Ok(resp.json().await.map_err(reqwest::Error::without_url)?)
}

/// Fetches recent RetroAchievements unlocks (`API_GetUserRecentAchievements.php`) for live polling.
pub async fn fetch_ra_recent_achievements(
    username: &str,
    api_key: &str,
    minutes: u32,
) -> Result<Vec<AchievementRecord>> {
    let url = format!(
        "https://retroachievements.org/API/API_GetUserRecentAchievements.php?z={}&y={}&u={}&m={}",
        win_util::url_encode_component(username),
        win_util::url_encode_component(api_key),
        win_util::url_encode_component(username),
        minutes.max(1)
    );
    let client = reqwest::Client::builder()
        .user_agent("FriendoLauncher/1.0")
        .timeout(Duration::from_secs(10))
        .build()?;
    let resp = client.get(&url).send().await.map_err(reqwest::Error::without_url)?;
    if !resp.status().is_success() {
        return Ok(Vec::new());
    }
    let arr: Vec<serde_json::Value> = resp.json().await.unwrap_or_default();
    let mut out = Vec::new();
    for item in arr {
        let aid = item.get("AchievementID").and_then(|v| v.as_u64()).unwrap_or(0);
        let gid = item.get("GameID").and_then(|v| v.as_u64()).unwrap_or(0);
        let badge = item.get("BadgeName").and_then(|v| v.as_str());
        let hardcore = item
            .get("HardcoreMode")
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
            != 0;
        let date_str = item.get("Date").and_then(|v| v.as_str());
        out.push(AchievementRecord {
            id: format!("ra:{gid}:{aid}"),
            game_id: format!("ra:{gid}"),
            game_title: item
                .get("GameTitle")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            provider: "retroachievements".into(),
            title: item
                .get("Title")
                .and_then(|v| v.as_str())
                .unwrap_or("Achievement")
                .to_string(),
            description: item
                .get("Description")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            icon_url: badge.map(|b| format!("https://media.retroachievements.org/Badge/{b}.png")),
            icon_locked_url: badge
                .map(|b| format!("https://media.retroachievements.org/Badge/{b}_lock.png")),
            points: item.get("Points").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
            rarity_pct: None,
            unlocked: true,
            hardcore,
            unlocked_at: date_str.and_then(parse_ra_datetime_ms),
        });
    }
    Ok(out)
}

/// Fetches followed RetroAchievements friends (`API_GetUsersIFollow.php`) for leaderboard comparison.
pub async fn fetch_ra_friends(
    vault: &SecretVault,
    settings: &ShellSettings,
) -> Result<Vec<RaFriendComparison>> {
    if !settings.ra_enabled || settings.ra_username.trim().is_empty() {
        return Ok(Vec::new());
    }
    let Some(api_key) = vault.get_secret("ra_api_key")? else {
        return Ok(Vec::new());
    };
    let url = format!(
        "https://retroachievements.org/API/API_GetUsersIFollow.php?z={}&y={}&c=50",
        win_util::url_encode_component(&settings.ra_username),
        win_util::url_encode_component(&api_key),
    );
    let client = reqwest::Client::builder()
        .user_agent("FriendoLauncher/1.0")
        .timeout(Duration::from_secs(10))
        .build()?;
    let resp = client.get(&url).send().await.map_err(reqwest::Error::without_url)?;
    if !resp.status().is_success() {
        return Ok(Vec::new());
    }
    let json: serde_json::Value = resp.json().await.map_err(reqwest::Error::without_url)?;
    let results = json
        .get("Results")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let mut out = Vec::new();
    for item in results {
        let username = item
            .get("User")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if username.is_empty() {
            continue;
        }
        let points = item.get("Points").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        out.push(RaFriendComparison {
            avatar_url: Some(format!(
                "https://media.retroachievements.org/UserPic/{username}.png"
            )),
            username,
            points,
            unlocked_count: 0,
            total_count: 0,
            mastered_titles: Vec::new(),
        });
    }
    Ok(out)
}

/// Fetches Xbox Live achievements for a game using its `TitleId` when `xbox_xsts_token` and
/// `xbox_xuid` (and optional `xbox_uhs`) are stored in the DPAPI `SecretVault`.
pub async fn fetch_xbox_achievements(
    vault: &SecretVault,
    game: &GameRecord,
    locale: &str,
) -> Result<Vec<AchievementRecord>> {
    let Some(title_id) = game.title_id.as_deref().filter(|s| !s.trim().is_empty()) else {
        return Ok(Vec::new());
    };
    let Some(xsts_token) = vault.get_secret("xbox_xsts_token")? else {
        return Ok(Vec::new());
    };
    let Some(xuid) = vault.get_secret("xbox_xuid")? else {
        return Ok(Vec::new());
    };
    let uhs = vault.get_secret("xbox_uhs")?.unwrap_or_default();
    let auth_header = if uhs.is_empty() {
        xsts_token
    } else {
        format!("XBL3.0 x={uhs};{xsts_token}")
    };

    let url = format!(
        "https://achievements.xboxlive.com/users/xuid({})/achievements?titleId={}&maxItems=200",
        win_util::url_encode_component(&xuid),
        win_util::url_encode_component(title_id),
    );
    let accept_lang = if crate::i18n::is_english(locale) {
        "en-US,pt-BR"
    } else {
        "pt-BR,en-US"
    };
    let default_name = if crate::i18n::is_english(locale) {
        "Xbox Achievement"
    } else {
        "Conquista Xbox"
    };
    let client = reqwest::Client::builder()
        .user_agent("FriendoLauncher/1.0")
        .timeout(Duration::from_secs(12))
        .build()?;
    let resp = client
        .get(&url)
        .header("Authorization", auth_header)
        .header("x-xbl-contract-version", "2")
        .header("Accept-Language", accept_lang)
        .send()
        .await?;
    if !resp.status().is_success() {
        return Ok(Vec::new());
    }
    let json: serde_json::Value = resp.json().await.map_err(reqwest::Error::without_url)?;
    let mut out = Vec::new();
    if let Some(arr) = json.get("achievements").and_then(|v| v.as_array()) {
        for item in arr {
            let aid = item.get("id").and_then(|v| v.as_str()).unwrap_or("0");
            let name = item
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or(default_name)
                .to_string();
            let unlocked = item
                .get("progressState")
                .and_then(|v| v.as_str())
                .map(|s| s.eq_ignore_ascii_case("Achieved"))
                .unwrap_or(false);
            let desc = if unlocked {
                item.get("description")
            } else {
                item.get("lockedDescription")
                    .or_else(|| item.get("description"))
            }
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

            let points = item
                .get("rewards")
                .and_then(|v| v.as_array())
                .and_then(|a| a.first())
                .and_then(|r| r.get("value"))
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(0);
            let icon_url = item
                .get("mediaAssets")
                .and_then(|v| v.as_array())
                .and_then(|a| a.first())
                .and_then(|m| m.get("url"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let unlocked_at = item
                .pointer("/progression/timeUnlocked")
                .and_then(|v| v.as_str())
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                .map(|dt| dt.timestamp_millis());
            let rarity_pct = item
                .pointer("/rarity/currentPercentage")
                .and_then(|v| v.as_f64())
                .map(|p| p as f32);

            out.push(AchievementRecord {
                id: format!("xbox:{title_id}:{aid}"),
                game_id: game.id.clone(),
                game_title: game.title.clone(),
                provider: "xbox".into(),
                title: name,
                description: desc,
                icon_url,
                icon_locked_url: None,
                points,
                rarity_pct,
                unlocked,
                hardcore: false,
                unlocked_at,
            });
        }
    }
    Ok(out)
}

/// Fetches achievements for any game (Steam local binary VDF + Web API, RetroAchievements + `rcheevos` hash,
/// Xbox Live `TitleId`, or SQLite cache), persists to SQLite, and returns the unified summary.
pub async fn fetch_game_achievements(
    db: &Database,
    vault: &SecretVault,
    settings: &ShellSettings,
    game: &GameRecord,
) -> Result<GameAchievementsSummary> {
    let locale = crate::i18n::resolve_locale(&settings.language);
    let mut fetched: Vec<AchievementRecord> = Vec::new();
    let mut updated_game = game.clone();
    let mut game_dirty = false;

    match game.provider {
        GameProviderId::Steam => {
            if let Ok(appid) = game.provider_game_id.parse::<u32>() {
                if let Some(steam_path) = steam::get_steam_path() {
                    let acct = steam::get_active_steam_account(&steam_path);
                    if let Some((uid, id64)) = acct {
                        if let Ok(local) = parse_steam_local_achievements(
                            &steam_path,
                            uid,
                            appid,
                            &game.id,
                            &game.title,
                            locale,
                        ) {
                            fetched = local;
                        }
                        enrich_steam_achievements_web(vault, Some(id64), appid, game, locale, &mut fetched)
                            .await;
                    } else {
                        enrich_steam_achievements_web(vault, None, appid, game, locale, &mut fetched).await;
                    }
                }
            }
        }
        GameProviderId::Emulator => {
            if settings.ra_enabled {
                // 1. Compute rcheevos ROM hash if missing
                if updated_game.rom_hash_ra.is_none() {
                    if let Some(rom_path) = updated_game.executable_path.clone() {
                        // Hashing reads up to 64 MiB (and may unzip): keep it off the async runtime.
                        let platform_id = game.platform_id.clone();
                        let hashed = tokio::task::spawn_blocking(move || {
                            rcheevos_hash::hash_rom_for_platform(Path::new(&rom_path), &platform_id)
                        })
                        .await;
                        if let Ok(Ok(hash)) = hashed {
                            updated_game.rom_hash_ra = Some(hash);
                            game_dirty = true;
                        }
                    }
                }
                // 2. Resolve RA GameID from hash if missing
                if updated_game.ra_game_id.is_none() {
                    if let Some(ref hash) = updated_game.rom_hash_ra {
                        if let Ok(Some(gid)) = resolve_ra_game_id(hash).await {
                            updated_game.ra_game_id = Some(gid);
                            game_dirty = true;
                        }
                    }
                }
                // 3. Fetch user progress if RA username & API key configured
                if let Some(ra_gid) = updated_game.ra_game_id {
                    if !settings.ra_username.trim().is_empty() {
                        if let Ok(Some(api_key)) = vault.get_secret("ra_api_key") {
                            if let Ok(ra_list) = fetch_ra_game_progress(
                                &settings.ra_username,
                                &api_key,
                                ra_gid,
                                &updated_game,
                            )
                            .await
                            {
                                fetched = ra_list;
                            }
                        }
                    }
                }
            }
        }
        GameProviderId::Xbox => {
            if let Ok(xbox_list) = fetch_xbox_achievements(vault, game, locale).await {
                fetched = xbox_list;
            }
        }
        _ => {}
    }

    let locale_key = format!("achievements_locale:{}", game.id);
    if fetched.is_empty() {
        fetched = db.list_achievements(Some(&game.id)).unwrap_or_default();
    } else {
        let _ = db.upsert_achievements(&game.id, &fetched);
        let _ = db.set_kv(&locale_key, &locale);
    }

    let summary = build_summary_from_records(&updated_game, fetched);

    if updated_game.achievements_unlocked != summary.unlocked
        || updated_game.achievements_total != summary.total
        || updated_game.mastered_hardcore != summary.mastered_hardcore
        || game_dirty
    {
        updated_game.achievements_unlocked = summary.unlocked;
        updated_game.achievements_total = summary.total;
        updated_game.mastered_hardcore = summary.mastered_hardcore;
        let _ = db.save_game_exact(&updated_game);
    }

    Ok(summary)
}

fn merge_localized_steam_achievements(
    local: Vec<AchievementRecord>,
    cached: Vec<AchievementRecord>,
) -> Vec<AchievementRecord> {
    if cached.is_empty() {
        return local;
    }
    let mut prev_by_id: HashMap<String, AchievementRecord> =
        cached.into_iter().map(|r| (r.id.clone(), r)).collect();
    let mut merged = Vec::with_capacity(local.len().max(prev_by_id.len()));
    for mut rec in local {
        if let Some(prev) = prev_by_id.remove(&rec.id) {
            rec.unlocked = rec.unlocked || prev.unlocked;
            rec.unlocked_at = rec.unlocked_at.or(prev.unlocked_at);
            rec.rarity_pct = rec.rarity_pct.or(prev.rarity_pct);
            rec.hardcore = rec.hardcore || prev.hardcore;
            if rec.icon_url.is_none() {
                rec.icon_url = prev.icon_url;
            }
            if rec.icon_locked_url.is_none() {
                rec.icon_locked_url = prev.icon_locked_url;
            }
        }
        merged.push(rec);
    }
    for (_, leftover) in prev_by_id {
        merged.push(leftover);
    }
    merged
}

/// Lists achievement summaries across all games in SQLite (automatically hydrating local Steam
/// offline achievements when no cached records exist yet!).
pub fn list_all_achievement_summaries(
    db: &Database,
    game_id: Option<&str>,
) -> Result<Vec<GameAchievementsSummary>> {
    // The HUD and detail page only request the active game. The overview
    // keeps counters, not hundreds of descriptions and artwork URLs.
    let games = match game_id {
        Some(id) => db.get_game(id)?.into_iter().collect(),
        None => db.list_games()?,
    };
    let all_cached = db.list_achievements(game_id)?;

    let mut by_game: HashMap<String, Vec<AchievementRecord>> = HashMap::new();
    for a in all_cached {
        by_game.entry(a.game_id.clone()).or_default().push(a);
    }

    let steam_ctx = steam::get_steam_path().and_then(|p| {
        let uid = steam::get_active_steam_account_id(&p)?;
        Some((p, uid))
    });

    let locale = crate::i18n::resolve_locale(&db.get_settings().language);
    let mut summaries = Vec::new();
    for game in games {
        let mut records = by_game.remove(&game.id).unwrap_or_default();
        let locale_key = format!("achievements_locale:{}", game.id);
        let cached_locale = db.get_kv::<String>(&locale_key).ok().flatten();
        let locale_stale = game_id.is_some() && cached_locale.as_deref() != Some(locale);
        if (records.is_empty() || locale_stale) && game.provider == GameProviderId::Steam {
            if let (Some((ref sp, uid)), Ok(appid)) = (&steam_ctx, game.provider_game_id.parse::<u32>())
            {
                if let Ok(local) =
                    parse_steam_local_achievements(sp, *uid, appid, &game.id, &game.title, locale)
                {
                    if !local.is_empty() {
                        let merged = merge_localized_steam_achievements(local, records);
                        let _ = db.upsert_achievements(&game.id, &merged);
                        let _ = db.set_kv(&locale_key, &locale);
                        records = merged;
                    }
                }
            }
        }
        if !records.is_empty() || game.achievements_total > 0 {
            let mut summary = build_summary_from_records(&game, records);
            if game_id.is_none() {
                summary.achievements = Vec::new();
            }
            summaries.push(summary);
        }
    }

    summaries.sort_by(|a, b| {
        b.unlocked
            .cmp(&a.unlocked)
            .then_with(|| a.game_title.cmp(&b.game_title))
    });
    Ok(summaries)
}

pub fn build_summary_from_records(
    game: &GameRecord,
    achievements: Vec<AchievementRecord>,
) -> GameAchievementsSummary {
    let total = if achievements.is_empty() {
        game.achievements_total
    } else {
        achievements.len() as u32
    };
    let unlocked = if achievements.is_empty() {
        game.achievements_unlocked
    } else {
        achievements.iter().filter(|a| a.unlocked).count() as u32
    };
    let points_total: u32 = achievements.iter().map(|a| a.points).sum();
    let points_earned: u32 = achievements
        .iter()
        .filter(|a| a.unlocked)
        .map(|a| a.points)
        .sum();
    let completion_pct = if total > 0 {
        (unlocked as f32 / total as f32) * 100.0
    } else {
        0.0
    };
    let mastered_hardcore = if game.provider == GameProviderId::Emulator {
        total > 0
            && !achievements.is_empty()
            && achievements.iter().all(|a| a.unlocked && a.hardcore)
    } else {
        total > 0 && unlocked == total
    };
    let beaten = total > 0 && unlocked == total;

    GameAchievementsSummary {
        game_id: game.id.clone(),
        game_title: game.title.clone(),
        platform_id: game.platform_id.clone(),
        provider: game.provider.as_str().to_string(),
        unlocked,
        total,
        points_earned,
        points_total,
        completion_pct,
        mastered_hardcore,
        beaten,
        achievements,
    }
}

fn parse_ra_datetime_ms(raw: &str) -> Option<i64> {
    chrono::NaiveDateTime::parse_from_str(raw.trim(), "%Y-%m-%d %H:%M:%S")
        .ok()
        .map(|dt| dt.and_utc().timestamp_millis())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overview_keeps_totals_and_only_detail_loads_records() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let db = Database::open(&dir).unwrap();
        for id in ["a", "b"] {
            let game = win_util::base_game_record(
                id.into(), GameProviderId::Manual, id.into(), "pc", "PC", id.into(),
            );
            db.upsert_game(&game).unwrap();
            let rows: Vec<_> = (0..100).map(|i| AchievementRecord {
                id: format!("{id}:{i}"),
                game_id: id.into(),
                game_title: id.into(),
                provider: "local".into(),
                title: format!("Desafio {i}"),
                description: "Termine a fase".into(),
                icon_url: None,
                icon_locked_url: None,
                points: 10,
                rarity_pct: None,
                unlocked: i < 20,
                hardcore: false,
                unlocked_at: None,
            }).collect();
            db.upsert_achievements(id, &rows).unwrap();
        }
        let overview = list_all_achievement_summaries(&db, None).unwrap();
        assert_eq!(overview.len(), 2);
        for s in &overview {
            assert_eq!((s.total, s.unlocked, s.points_earned), (100, 20, 200));
            assert!(s.achievements.is_empty());
        }
        let detail = list_all_achievement_summaries(&db, Some("a")).unwrap();
        assert_eq!(detail.len(), 1);
        assert_eq!(detail[0].achievements.len(), 100);
        assert!(detail[0].achievements.iter().all(|a| a.game_id == "a"));
        let mut full = detail.clone();
        full.extend(list_all_achievement_summaries(&db, Some("b")).unwrap());
        println!("Dados de 200 conquistas, completos {} bytes, resumo {} bytes",
            serde_json::to_vec(&full).unwrap().len(), serde_json::to_vec(&overview).unwrap().len());
        drop(db);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn parses_real_steam_binary_vdf_schema_and_user_stats() {
        // Build synthetic Steam UserGameStatsSchema_730.bin matching real Valve binary VDF layout
        let mut schema = Vec::new();
        schema.push(0x00);
        schema.extend_from_slice(b"730\0");
        schema.push(0x00);
        schema.extend_from_slice(b"stats\0");
        schema.push(0x00);
        schema.extend_from_slice(b"2\0");
        schema.push(0x01);
        schema.extend_from_slice(b"type\0ACHIEVEMENTS\0");
        schema.push(0x00);
        schema.extend_from_slice(b"bits\0");
        // Bit 0: unlocked
        schema.push(0x00);
        schema.extend_from_slice(b"0\0");
        schema.push(0x01);
        schema.extend_from_slice(b"name\0ACH_FIRST_WIN\0");
        schema.push(0x00);
        schema.extend_from_slice(b"display\0");
        schema.push(0x00);
        schema.extend_from_slice(b"name\0");
        schema.push(0x01);
        schema.extend_from_slice("brazilian\0Primeira Vitória\0".as_bytes());
        schema.push(0x01);
        schema.extend_from_slice(b"english\0First Victory\0");
        schema.push(0x08);
        schema.push(0x01);
        schema.extend_from_slice("desc\0Vença sua primeira partida\0".as_bytes());
        schema.push(0x01);
        schema.extend_from_slice(b"icon\0win.jpg\0");
        schema.push(0x01);
        schema.extend_from_slice(b"icon_gray\0win_gray.jpg\0");
        schema.push(0x08); // end display
        schema.push(0x08); // end bit 0
        // Bit 1: locked
        schema.push(0x00);
        schema.extend_from_slice(b"1\0");
        schema.push(0x01);
        schema.extend_from_slice(b"name\0ACH_MASTER\0");
        schema.push(0x00);
        schema.extend_from_slice(b"display\0");
        schema.push(0x01);
        schema.extend_from_slice(b"name\0Mestre Supremo\0");
        schema.push(0x01);
        schema.extend_from_slice("desc\0Alcance 100 vitórias\0".as_bytes());
        schema.push(0x08); // end display
        schema.push(0x08); // end bit 1
        schema.push(0x08); // end bits
        schema.push(0x08); // end stat 2
        schema.push(0x08); // end stats
        schema.push(0x08); // end 730

        // Build synthetic UserGameStats_28407232_730.bin
        let mut user = Vec::new();
        user.push(0x00);
        user.extend_from_slice(b"cache\0");
        user.push(0x00);
        user.extend_from_slice(b"2\0");
        user.push(0x02);
        user.extend_from_slice(b"data\0");
        user.extend_from_slice(&0b01u32.to_le_bytes()); // bit 0 unlocked, bit 1 locked
        user.push(0x00);
        user.extend_from_slice(b"AchievementTimes\0");
        user.push(0x02);
        user.extend_from_slice(b"0\0");
        user.extend_from_slice(&1_700_000_000u32.to_le_bytes());
        user.push(0x08); // end AchievementTimes
        user.push(0x08); // end stat 2
        user.push(0x08); // end cache

        let parsed_pt = parse_steam_stats_buffers(
            &schema,
            Some(&user),
            730,
            "steam:730",
            "Counter-Strike 2",
            "pt-BR",
        );
        assert_eq!(parsed_pt.len(), 2);
        assert_eq!(parsed_pt[0].title, "Primeira Vitória");
        assert!(parsed_pt[0].unlocked);
        assert_eq!(parsed_pt[0].unlocked_at, Some(1_700_000_000_000));
        assert!(parsed_pt[0]
            .icon_url
            .as_deref()
            .unwrap()
            .ends_with("/730/win.jpg"));

        assert_eq!(parsed_pt[1].title, "Mestre Supremo");
        assert!(!parsed_pt[1].unlocked);
        assert_eq!(parsed_pt[1].unlocked_at, None);

        let parsed_en = parse_steam_stats_buffers(
            &schema,
            Some(&user),
            730,
            "steam:730",
            "Counter-Strike 2",
            "en",
        );
        assert_eq!(parsed_en[0].title, "First Victory");
        // Single-string non-localized entries still fall back cleanly.
        assert_eq!(parsed_en[1].title, "Mestre Supremo");

        // Regression: locale refresh without local stats must preserve API-cached progress.
        let local_no_stats = parse_steam_stats_buffers(
            &schema,
            None,
            730,
            "steam:730",
            "Counter-Strike 2",
            "en",
        );
        assert!(!local_no_stats[0].unlocked);
        let merged = merge_localized_steam_achievements(local_no_stats, parsed_pt);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].title, "First Victory");
        assert!(merged[0].unlocked);
        assert_eq!(merged[0].unlocked_at, Some(1_700_000_000_000));
    }
}
