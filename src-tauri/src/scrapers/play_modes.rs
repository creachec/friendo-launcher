//! Play modes: how a game can be played (alone, co-op on the couch, split screen,
//! online...). Normalised to a small set of stable tags so the Organizer can filter
//! by them whatever the source (Steam store categories or IGDB).

use serde_json::Value;

pub const SINGLE: &str = "single";
/// Multiplayer of some kind, the source doesn't say which.
pub const MULTIPLAYER: &str = "multiplayer";
/// Co-op, the source doesn't say local or online.
pub const COOP: &str = "coop";
pub const COOP_LOCAL: &str = "coop_local";
pub const COOP_ONLINE: &str = "coop_online";
/// Several players on one screen (shared or split).
pub const SHARED_SCREEN: &str = "shared_screen";
/// Competitive, the source doesn't say local or online.
pub const PVP: &str = "pvp";
pub const PVP_LOCAL: &str = "pvp_local";
pub const PVP_ONLINE: &str = "pvp_online";
pub const MMO: &str = "mmo";
pub const REMOTE_PLAY: &str = "remote_play";
/// Steam "Full controller support": plays from the couch without a mouse.
pub const CONTROLLER: &str = "controller";

/// Every tag, in display order.
pub const ALL: [&str; 12] = [
    SINGLE, MULTIPLAYER, COOP, COOP_LOCAL, COOP_ONLINE, SHARED_SCREEN, PVP, PVP_LOCAL, PVP_ONLINE,
    MMO, REMOTE_PLAY, CONTROLLER,
];

fn push(out: &mut Vec<String>, tag: &str) {
    if !out.iter().any(|t| t == tag) {
        out.push(tag.to_string());
    }
}

/// Keeps known tags only, without duplicates, in display order.
pub fn normalize(tags: &[String]) -> Vec<String> {
    ALL.iter()
        .filter(|t| tags.iter().any(|x| x == *t))
        .map(|t| t.to_string())
        .collect()
}

/// Steam store `appdetails` → `data.categories` (`[{ "id": 2, "description": "…" }]`).
/// Category ids are stable across store languages, so they are used, not the text.
pub fn from_steam_categories(categories: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let Some(arr) = categories.as_array() else {
        return out;
    };
    for cat in arr {
        match cat.get("id").and_then(Value::as_i64) {
            Some(2) => push(&mut out, SINGLE),
            Some(1) => push(&mut out, MULTIPLAYER),
            Some(9) => push(&mut out, COOP),
            Some(38) => push(&mut out, COOP_ONLINE),
            Some(39) => {
                push(&mut out, COOP_LOCAL);
                push(&mut out, SHARED_SCREEN);
            }
            Some(24) => push(&mut out, SHARED_SCREEN),
            Some(49) => push(&mut out, PVP),
            Some(36) => push(&mut out, PVP_ONLINE),
            Some(37) => {
                push(&mut out, PVP_LOCAL);
                push(&mut out, SHARED_SCREEN);
            }
            Some(20) => push(&mut out, MMO),
            Some(44) => push(&mut out, REMOTE_PLAY),
            Some(28) => push(&mut out, CONTROLLER),
            _ => {}
        }
    }
    normalize(&out)
}

/// IGDB `game_modes.name` + `multiplayer_modes.*`. Returns the tags and the most
/// players on one machine (`offlinecoopmax` / `offlinemax`), when IGDB knows it.
pub fn from_igdb(game: &Value) -> (Vec<String>, Option<u8>) {
    let mut out = Vec::new();
    if let Some(modes) = game.get("game_modes").and_then(Value::as_array) {
        for m in modes {
            let name = m
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            if name.contains("single") {
                push(&mut out, SINGLE);
            } else if name.contains("massively") || name.contains("mmo") {
                push(&mut out, MMO);
            } else if name.contains("co-op") || name.contains("cooperative") {
                push(&mut out, COOP);
            } else if name.contains("split") {
                push(&mut out, SHARED_SCREEN);
            } else if name.contains("multiplayer") || name.contains("battle royale") {
                push(&mut out, MULTIPLAYER);
            }
        }
    }
    let mut max_local: Option<u8> = None;
    if let Some(mm) = game.get("multiplayer_modes").and_then(Value::as_array) {
        let flag = |m: &Value, k: &str| m.get(k).and_then(Value::as_bool).unwrap_or(false);
        let num = |m: &Value, k: &str| m.get(k).and_then(Value::as_u64).unwrap_or(0);
        for m in mm {
            if flag(m, "offlinecoop") {
                push(&mut out, COOP_LOCAL);
            }
            if flag(m, "onlinecoop") {
                push(&mut out, COOP_ONLINE);
            }
            if flag(m, "splitscreen") {
                push(&mut out, SHARED_SCREEN);
            }
            let local = num(m, "offlinecoopmax").max(num(m, "offlinemax"));
            if local > 1 {
                let local = u8::try_from(local.min(64)).unwrap_or(64);
                max_local = Some(max_local.map_or(local, |cur| cur.max(local)));
                // Several players on one machine without co-op: they play against each other.
                if !flag(m, "offlinecoop") {
                    push(&mut out, PVP_LOCAL);
                }
            }
            if num(m, "onlinemax") > 1 && !flag(m, "onlinecoop") {
                push(&mut out, PVP_ONLINE);
            }
        }
    }
    (normalize(&out), max_local)
}

/// Adds `tags` (unknown ones dropped) and the local player count to `game`.
/// Tags only grow: a source that knows less never erases what another one found.
pub fn merge_into(game: &mut crate::models::GameRecord, tags: &[String], max_local: Option<u8>) {
    if !tags.is_empty() {
        let mut all = game.play_modes.clone();
        all.extend(tags.iter().cloned());
        game.play_modes = normalize(&all);
    }
    if let Some(n) = max_local.filter(|n| *n > 1) {
        game.max_local_players = Some(game.max_local_players.map_or(n, |cur| cur.max(n)));
    }
}

/// Parses Skraper / EmulationStation `<players>` strings such as `"1"`, `"1-4"`,
/// `"2-4"`, `"4"`, `"1-2 (Co-op)"` into normalized play-mode tags and max local players.
pub fn from_players_text(raw: &str) -> (Vec<String>, Option<u8>) {
    let text = raw.trim();
    if text.is_empty() {
        return (Vec::new(), None);
    }
    let mut nums = Vec::new();
    let mut cur = String::new();
    for ch in text.chars() {
        if ch.is_ascii_digit() {
            cur.push(ch);
        } else if !cur.is_empty() {
            if let Ok(v) = cur.parse::<u16>() {
                nums.push(v);
            }
            cur.clear();
        }
    }
    if !cur.is_empty() {
        if let Ok(v) = cur.parse::<u16>() {
            nums.push(v);
        }
    }
    let Some(&max_raw) = nums.iter().max() else {
        return (Vec::new(), None);
    };
    if max_raw == 0 {
        return (Vec::new(), None);
    }
    let max_players = u8::try_from(max_raw.min(64)).unwrap_or(64);
    let min_players = nums.iter().copied().min().unwrap_or(1);
    let low = text.to_ascii_lowercase();
    let mut out = Vec::new();
    if min_players <= 1 {
        push(&mut out, SINGLE);
    }
    if max_players >= 2 {
        push(&mut out, MULTIPLAYER);
        push(&mut out, SHARED_SCREEN);
        if low.contains("co-op") || low.contains("coop") {
            push(&mut out, COOP);
            push(&mut out, COOP_LOCAL);
        } else {
            push(&mut out, PVP_LOCAL);
        }
        return (normalize(&out), Some(max_players));
    }
    (normalize(&out), Some(1))
}

/// Applies a user's manual couch-player choice (`None` = clear to automatic,
/// `Some(1)` = solo only, `Some(n >= 2)` = couch multiplayer up to `n` players).
pub fn apply_manual_couch(existing: &[String], max_players: Option<u8>) -> (Vec<String>, Option<u8>) {
    let mut tags: Vec<String> = existing
        .iter()
        .filter(|t| !matches!(t.as_str(), COOP_LOCAL | PVP_LOCAL | SHARED_SCREEN))
        .cloned()
        .collect();
    match max_players {
        None => (normalize(&tags), None),
        Some(0 | 1) => {
            push(&mut tags, SINGLE);
            (normalize(&tags), None)
        }
        Some(n) => {
            let capped = n.min(64);
            push(&mut tags, MULTIPLAYER);
            push(&mut tags, SHARED_SCREEN);
            // Preserve existing local co-op/pvp intent if present; otherwise keep shared_screen.
            for tag in existing {
                if matches!(tag.as_str(), COOP_LOCAL | PVP_LOCAL) {
                    push(&mut tags, tag);
                }
            }
            (normalize(&tags), Some(capped))
        }
    }
}

/// The extra IGDB fields to ask for (appended to the `fields` list).
pub const IGDB_FIELDS: &str = "game_modes.name,multiplayer_modes.offlinecoop,multiplayer_modes.offlinecoopmax,\
multiplayer_modes.offlinemax,multiplayer_modes.onlinecoop,multiplayer_modes.onlinemax,multiplayer_modes.splitscreen";

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn steam_categories_map_by_id() {
        let cats = json!([
            {"id": 2, "description": "Um jogador"},
            {"id": 39, "description": "Cooperativo em tela compartilhada/dividida"},
            {"id": 38, "description": "Cooperativo online"},
            {"id": 28, "description": "Compatibilidade total com controle"},
            {"id": 62, "description": "Family Sharing"}
        ]);
        assert_eq!(
            from_steam_categories(&cats),
            vec![SINGLE, COOP_LOCAL, COOP_ONLINE, SHARED_SCREEN, CONTROLLER]
        );
        assert!(from_steam_categories(&json!(null)).is_empty());
    }

    #[test]
    fn igdb_modes_and_couch_player_count() {
        let game = json!({
            "game_modes": [{"name": "Single player"}, {"name": "Co-operative"}, {"name": "Split screen"}],
            "multiplayer_modes": [
                {"offlinecoop": true, "offlinecoopmax": 4, "onlinecoop": true, "splitscreen": true},
                {"offlinemax": 2}
            ]
        });
        let (tags, max) = from_igdb(&game);
        assert_eq!(tags, vec![SINGLE, COOP, COOP_LOCAL, COOP_ONLINE, SHARED_SCREEN, PVP_LOCAL]);
        assert_eq!(max, Some(4));
        assert_eq!(from_igdb(&json!({})), (Vec::new(), None));
    }

    #[test]
    fn skraper_players_text_maps_couch_multiplayer() {
        let (tags, max) = from_players_text("1-4");
        assert_eq!(max, Some(4));
        assert!(tags.contains(&SHARED_SCREEN.to_string()));
        assert!(tags.contains(&PVP_LOCAL.to_string()));
        assert!(tags.contains(&SINGLE.to_string()));

        let (coop_tags, coop_max) = from_players_text("1-2 Co-op");
        assert_eq!(coop_max, Some(2));
        assert!(coop_tags.contains(&COOP_LOCAL.to_string()));

        let (solo_tags, solo_max) = from_players_text("1");
        assert_eq!(solo_tags, vec![SINGLE]);
        assert_eq!(solo_max, Some(1));
    }

    #[test]
    fn manual_couch_players_sets_and_clears_local_tags() {
        let (tags, max) = apply_manual_couch(&[SINGLE.into(), CONTROLLER.into()], Some(4));
        assert_eq!(max, Some(4));
        assert!(tags.contains(&SHARED_SCREEN.to_string()));
        assert!(tags.contains(&CONTROLLER.to_string()));

        let (solo, solo_max) = apply_manual_couch(&tags, Some(1));
        assert_eq!(solo_max, None);
        assert!(!solo.contains(&SHARED_SCREEN.to_string()));
    }

    #[test]
    fn online_versus_without_coop_is_pvp() {
        let (tags, max) = from_igdb(&json!({
            "game_modes": [{"name": "Multiplayer"}, {"name": "Battle Royale"}],
            "multiplayer_modes": [{"onlinemax": 100}]
        }));
        assert_eq!(tags, vec![MULTIPLAYER, PVP_ONLINE]);
        assert_eq!(max, None);
    }

    #[test]
    fn normalize_drops_unknown_and_duplicates() {
        let raw = vec!["coop_local".to_string(), "x".into(), "single".into(), "single".into()];
        assert_eq!(normalize(&raw), vec![SINGLE, COOP_LOCAL]);
    }
}
