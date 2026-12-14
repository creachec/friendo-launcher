//! Read-only view of the signed-in Friendo Voice player. Credentials, raw
//! account objects, session IDs and API errors never go to the webview.
use super::friendo_voice::{FriendoVoiceManager, DEFAULT_FRIENDO_VOZ_BASE, DEFAULT_SPACEBAR_API};
use super::platform_stats::{fetch_platform_games, Library};
use crate::{models::ShellSettings, vault::SecretVault};
use anyhow::{ensure, Result};
use reqwest::{Client, Url};
use serde_json::{json, Value};
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

struct Saved {
    owner: String,
    source: String,
    at: Instant,
    library: Library,
}

/// Boot sync and the player screen share one in-flight paginated read.
/// A new account never inherits the previous account's library.
#[derive(Default)]
pub struct LibraryCache(Mutex<Option<Saved>>);
impl LibraryCache {
    pub async fn get(
        &self,
        http: &Client,
        media: &str,
        token: &str,
        owner: &str,
        force: bool,
    ) -> Result<Library> {
        let media = origin(media, DEFAULT_FRIENDO_VOZ_BASE)?;
        let start = Instant::now();
        let mut guard = self.0.lock().await;
        if let Some(c) = guard.as_ref() {
            if c.owner == owner
                && c.source == media
                && (c.at >= start || (!force && c.at.elapsed() < Duration::from_secs(180)))
            {
                return Ok(c.library.clone());
            }
        }
        *guard = None;
        let mut library = fetch_platform_games(http, &media, token, owner).await?;
        for item in &mut library.items {
            item.icon = item.icon.as_deref().and_then(|url| asset(&media, url));
        }
        *guard = Some(Saved {
            owner: owner.into(),
            source: media,
            at: Instant::now(),
            library: library.clone(),
        });
        Ok(library)
    }
    pub fn clear(&self) {
        if let Ok(mut guard) = self.0.try_lock() {
            *guard = None;
        }
    }
}

fn origin(base: &str, default: &str) -> Result<String> {
    let s = base.trim().trim_end_matches('/');
    let url = Url::parse(if s.is_empty() { default } else { s })?;
    ensure!(
        url.scheme() == "https"
            && url.password().is_none()
            && url.username().is_empty()
            && url.query().is_none()
            && url.fragment().is_none(),
        "invalid server"
    );
    Ok(url.to_string().trim_end_matches('/').to_owned())
}

fn asset(media: &str, path: &str) -> Option<String> {
    if path.is_empty() || path.len() > 2048 || path.contains('\\') || path.starts_with("//") {
        return None;
    }
    let url = if path.starts_with('/') {
        Url::parse(media).ok()?.join(path).ok()?
    } else {
        Url::parse(path).ok()?
    };
    (url.scheme() == "https" && url.username().is_empty() && url.password().is_none())
        .then(|| url.to_string())
}

fn text(value: &Value, n: usize) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(n).collect())
}
fn rows(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}
fn color(v: &Value) -> Option<String> {
    if let Some(n) = v.as_u64().filter(|n| *n <= 0xffffff) {
        return Some(format!("#{n:06x}"));
    }
    let hex = v.as_str()?.strip_prefix('#')?;
    (hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then(|| format!("#{hex}"))
}
fn art(api: &str, who: &Value, kind: &str) -> Option<String> {
    let hash = who[kind].as_str()?;
    if hash.starts_with("https:") {
        return asset(api, hash);
    }
    if hash.is_empty()
        || hash.len() > 150
        || !hash
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
    {
        return None;
    }
    let ext = if hash.starts_with("a_") { "gif" } else { "png" };
    let root = Url::parse(api).ok()?.origin().ascii_serialization();
    let id = who["id"].as_str()?;
    let size = if kind == "avatar" { 256 } else { 1024 };
    Some(format!("{root}/{kind}s/{id}/{hash}.{ext}?size={size}"))
}

fn identity(api: &str, media: &str, who: &Value, wear: &Value) -> Value {
    let image = |key: &str| {
        wear.pointer(key)
            .and_then(Value::as_str)
            .and_then(|s| asset(media, s))
    };
    json!({
        "id":who["id"].as_str(),"username":text(&who["username"],60),
        "name":text(&who["global_name"],60).or_else(||text(&who["username"],60)),
        "avatar": art(api,who,"avatar"), "banner":art(api,who,"banner"),
        "bio":who["bio"].as_str().and_then(|s|s.lines().find(|s|!s.trim().is_empty())).map(|s|s.chars().take(180).collect::<String>()),
        "accent":color(&who["accent_color"]).or_else(||color(&who["banner_color"])),
        "decoration":image("/decoration/static").or_else(||image("/decoration/animated")),
        "effect":image("/effect/static").or_else(||image("/effect/idle")),
        "plate":image("/nameplate/static"),
        "frameTop":image("/frame/top"),"frameBottom":image("/frame/bottom"),
        "border":color(&wear["frame"]["border"]), "glow":color(&wear["frame"]["glow"]),
        "tag":text(&wear["tag"]["tag"],12),"tagIcon":image("/tag/badge_icon"),"tagColor":color(&wear["tag"]["color"])
    })
}

fn accounts(data: &Value) -> Vec<Value> {
    let mut result = vec![];
    for kind in ["steam", "xbox", "playstation", "nintendo"] {
        let record = rows(&data["platform_accounts"])
            .find(|r| r["provider"] == kind && r["revoked"] != true && r["status"] != "revoked");
        let link = rows(&data["connections"]).find(|r| r["type"] == kind && r["revoked"] != true);
        if let Some(r) = record.or(link) {
            result.push(json!({"provider":kind, "name":text(&r["name"],70),
                "state":text(&r["status"],32).unwrap_or_else(||if r["verified"]==true{"verified".into()}else{"listed".into()}),
                "updated":r["synced_at"].as_u64()}));
        }
    }
    if let Some(name) = text(&data["riot"]["game_name"], 50) {
        result.push(json!({"provider":"riot","name":name,"state":"connected","updated":null}));
    }
    result
}

struct Reader {
    client: Client,
    api: String,
    media: String,
    token: String,
    me: Value,
    uid: String,
}
impl Reader {
    async fn open(
        fv: &FriendoVoiceManager,
        vault: &SecretVault,
        s: &ShellSettings,
    ) -> Result<Option<Self>> {
        let Some(token) = fv.load_token(vault) else {
            return Ok(None);
        };
        let api = origin(&s.friendo_voice_api_url, DEFAULT_SPACEBAR_API)?;
        let media = origin(&s.friendo_voice_media_url, DEFAULT_FRIENDO_VOZ_BASE)?;
        let client = Client::builder()
            .timeout(Duration::from_secs(12))
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        let me = client
            .get(format!("{api}/users/@me"))
            .header("Authorization", &token)
            .send()
            .await?
            .error_for_status()?
            .json::<Value>()
            .await?;
        let uid = me["id"].as_str().unwrap_or_default().to_owned();
        ensure!(valid_id(&uid), "invalid identity");
        Ok(Some(Self {
            client,
            api,
            media,
            token,
            me,
            uid,
        }))
    }
    async fn get(&self, path: &str) -> Result<Value> {
        let response = self
            .client
            .get(format!("{}/voz/perfis/{path}", self.media))
            .header("Authorization", &self.token)
            .send()
            .await?
            .error_for_status()?;
        Ok(response.json().await?)
    }
    async fn sessions(&self) -> Result<Option<Vec<Value>>> {
        let mut offset = 0;
        let mut out = vec![];
        let since = chrono::Utc::now().timestamp_millis() - 15 * 86_400_000;
        for _ in 0..10 {
            let page = self
                .get(&format!("{}/sessions?offset={offset}&limit=100", self.uid))
                .await?;
            if page["hidden"] == true {
                return Ok(None);
            }
            for item in rows(&page["items"]) {
                let Some(at) = item["started_at"].as_i64() else {
                    continue;
                };
                if at < since {
                    return Ok(Some(out));
                }
                out.push(json!({"at":at,"name":text(&item["name"],150),"ms":item["active_ms"].as_u64().unwrap_or(0),
                    "icon":item["icon"].as_str().and_then(|s|asset(&self.media,s))}));
            }
            let Some(next) = page["next_offset"].as_u64().filter(|n| *n > offset) else {
                break;
            };
            offset = next;
        }
        Ok(Some(out))
    }
    fn still_active(&self, fv: &FriendoVoiceManager, vault: &SecretVault) -> bool {
        fv.load_token(vault).as_ref() == Some(&self.token)
    }
}
fn valid_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 24 && s.bytes().all(|c| c.is_ascii_digit())
}

pub async fn snapshot(
    cache: &LibraryCache,
    fv: &FriendoVoiceManager,
    vault: &SecretVault,
    s: &ShellSettings,
    force: bool,
) -> Result<Option<Value>> {
    let Some(r) = Reader::open(fv, vault, s).await? else {
        return Ok(None);
    };
    let id = &r.uid;
    let path = format!("cosmetics?ids={id}");
    let (profile, look, sessions, games) = tokio::join!(
        r.get(id),
        r.get(&path),
        r.sessions(),
        cache.get(&r.client, &r.media, &r.token, id, force)
    );
    ensure!(r.still_active(fv, vault), "session changed");
    let partial = profile.is_err()
        || look.is_err()
        || sessions.is_err()
        || games
            .as_ref()
            .map_or(true, |lib| lib.items.len() < lib.total);
    let data = profile.unwrap_or_default();
    let cosmetics = look.unwrap_or_default();
    let stats = &data["games"]["stats"];
    let hidden = data["games"]["hidden"] == true || matches!(sessions, Ok(None));
    let output = json!({
        "player":identity(&r.api,&r.media,&r.me,&cosmetics["users"][id.as_str()]),
        "accounts":accounts(&data),"partial":partial,"library":games.ok(),"hidden":hidden,
        "current":if hidden {None}else{text(&data["games"]["current"]["name"],120)},
        "history":if hidden {None}else{sessions.ok().flatten()},
        "stats":if hidden || !stats.is_object(){Value::Null}else{json!({
            "games":stats["total_games"].as_u64(),"ms":stats["total_ms"].as_u64(),"sessions":stats["sessions"].as_u64()
        })}
    });
    Ok(Some(output))
}

fn valid_game(provider: &str, external: &str) -> bool {
    matches!(provider, "steam" | "xbox" | "playstation" | "nintendo")
        && !external.is_empty()
        && external.len() <= 140
        && external.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || b == b'-'
                || b == b'_'
                || (provider == "playstation" && b == b':')
        })
}
pub async fn details(
    fv: &FriendoVoiceManager,
    vault: &SecretVault,
    s: &ShellSettings,
    owner: &str,
    provider: &str,
    external: &str,
) -> Result<Vec<Value>> {
    ensure!(valid_game(provider, external), "unknown game");
    let Some(r) = Reader::open(fv, vault, s).await? else {
        return Ok(vec![]);
    };
    ensure!(owner == r.uid, "changed owner");
    let path = format!("{owner}/platform-games/{provider}/{external}/achievements");
    let data = r.get(&path).await?;
    ensure!(r.still_active(fv, vault), "session changed");
    Ok(rows(&data["items"])
        .take(1600)
        .map(|row| {
            json!({
                "title":text(&row["name"],160),"description":text(&row["description"],500),
                "icon":row["icon"].as_str().and_then(|s|asset(&r.media,s)),
                "unlocked":row["earned"]==true, "date":row["unlocked_at"].as_u64().or_else(||row["earned_at"].as_u64())
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    const API: &str = "https://voice.example/api/v9";
    const MEDIA: &str = "https://media.example";
    #[test]
    fn projection_keeps_equipped_look_and_excludes_credentials() {
        let me = json!({"id":"17","username":"player","avatar":"pic","banner":"a_bg","email":"private","token":"private","bio":"\nHello\nWorld","accent_color":65280});
        let wear = json!({"decoration":{"static":"/frame.png"},"tag":{"tag":"OK","color":"#44ee99"},"frame":{"top":"/top.webp","border":"url(evil)"}});
        let who = identity(API, MEDIA, &me, &wear);
        assert_eq!(
            who["avatar"],
            "https://voice.example/avatars/17/pic.png?size=256"
        );
        assert_eq!(
            who["banner"],
            "https://voice.example/banners/17/a_bg.gif?size=1024"
        );
        assert_eq!(who["decoration"], "https://media.example/frame.png");
        assert_eq!(who["tag"], "OK");
        assert_eq!(who["accent"], "#00ff00");
        assert_eq!(who["bio"], "Hello");
        assert!(who["border"].is_null());
        assert!(!who.to_string().contains("private"));
    }
    #[test]
    fn rejects_path_injection_and_unsafe_media() {
        for path in [
            "javascript:alert(1)",
            "data:image/png;base64,X",
            "//host/image",
            "file:///C:/a",
            "https://x@y/img",
            "http://insecure/a",
        ] {
            assert!(asset(MEDIA, path).is_none());
        }
        assert!(origin("http://bad.example", API).is_err());
        assert!(!valid_id("7/8"));
        assert!(!valid_game("steam", "/../../me"));
        assert!(!valid_game("xbox", "111?key=2"));
        assert!(!valid_game("unknown", "10"));
        assert!(valid_game("playstation", "trophy:NPWR00039_00:trophy2"));
        assert!(valid_game("steam", "730"));
    }
    #[test]
    fn platform_links_use_one_record_per_provider_without_raw_account_fields() {
        let data = json!({
            "platform_accounts":[{"provider":"steam","name":"one","credentials":"secret","status":"connected"}],
            "connections":[{"type":"steam","name":"two"},{"type":"xbox","revoked":true},{"type":"playstation","verified":true}]
        });
        let links = accounts(&data);
        assert_eq!(links.len(), 2);
        assert_eq!(links[0]["name"], "one");
        assert!(links[0].get("credentials").is_none());
        assert_eq!(links[1]["state"], "verified");
    }
    #[tokio::test]
    async fn cache_is_scoped_to_player_and_server_and_can_be_cleared() {
        let cache = LibraryCache::default();
        *cache.0.lock().await = Some(Saved {
            owner: "13".into(),
            source: MEDIA.into(),
            at: Instant::now(),
            library: Library {
                total: 9,
                ..Library::default()
            },
        });
        let http = Client::new();
        assert_eq!(
            cache
                .get(&http, &format!("{MEDIA}/"), "", "13", false)
                .await
                .unwrap()
                .total,
            9
        );
        cache.clear();
        assert!(cache.0.lock().await.is_none());
    }
}
