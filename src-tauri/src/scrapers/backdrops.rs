//! Native wide artwork. Never write over custom artwork or the database.
use super::public_art::{normalize_title, og_image};
use crate::models::{GameProviderId, GameRecord};
use anyhow::{ensure, Result};
use sha2::{Digest, Sha256};
use std::{
    path::Path,
    time::{Duration, SystemTime},
};
use tokio::{fs, sync::Semaphore};
static REQUESTS: Semaphore = Semaphore::const_new(2);
const STEAM: &str = "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/";
const NINTENDO: &str = "https://assets.nintendo.com/image/upload/";
const PARTY_BACKGROUND: &str = "https://www.nintendo.com/jp/switch/a7hla/assets/img/top/mv.webp";
const PARTY_COVER:&str="https://www.nintendo.com/eu/media/images/11_square_images/games_18/nintendo_switch_5/1x1_NSwitch_SuperMarioPartyJamboree_BASE.jpg";
const MAX_BYTES: usize = 8 * 1024 * 1024;

fn steam_id(game: &GameRecord, hero: &str) -> Option<String> {
    let hero = hero.replace('\\', "/").to_lowercase();
    let id = if hero.is_empty() || hero.contains("/appcache/librarycache/") {
        if game.provider != GameProviderId::Steam {
            return None;
        }
        game.provider_game_id.as_str()
    } else {
        hero.strip_prefix(STEAM)?
            .strip_suffix("/library_hero.jpg")?
    };
    (!id.is_empty() && id.len() <= 10 && id.bytes().all(|c| c.is_ascii_digit()))
        .then(|| id.to_owned())
}

fn candidate(game: &GameRecord) -> Option<String> {
    if game.hidden
        || game.provider == GameProviderId::WindowsApp
        || game.banner_path.as_ref().is_some_and(|x| !x.is_empty())
    {
        return None;
    }
    let hero = game.hero_path.as_deref().unwrap_or_default();
    if let Some(id) = steam_id(game, hero) {
        return Some(format!("{STEAM}{id}/library_hero_2x.jpg"));
    }
    if !hero.is_empty() {
        return None;
    }
    let name = normalize_title(&game.title);
    let path=match name.as_str() {
        "super mario party jamboree"=>"70010000084608/ba0572bf9d840b03bf9958809943fb3c76c3adfd6d8f2704b0f1b766f8aa4027",
        "towerfall" | "towerfall ascension"=>"70010000012888/809ee567395b865a5762f7d218f65efaf350d6294b358661580fdcd8adc25d10",
        "minecraft" | "minecraft java edition" | "minecraft for windows"=>"70010000000964/a28a81253e919298beab2295e39a56b7a5140ef15abdb56135655e5c221b2a3a",
        "monopoly" if game.executable_path.as_deref().is_some_and(|s|s.to_ascii_uppercase().contains("01002C201BC40000")) =>
            "70010000069639/8248e2edec2e8c106a26cb174fd4ae108207cf21ffd6012704f60ef5540cb79c",
        "petit planet"=>return Some("https://fastcdn.hoyoverse.com/mi18n/hyg_global/m20261011hy1hq1ups0/upload/a557f875d7773bf86da49e7854220a65_6610251049932288884.jpg".into()),
        _ if game.provider_game_id.starts_with("switch:") && (3..=96).contains(&name.len()) && name.is_ascii() => {
            return Some(format!("https://www.nintendo.com/us/store/products/{}-switch/",name.replace(' ',"-")))
        },
        _=>return None
    };
    Some(format!("{NINTENDO}store/software/switch/{path}"))
}

// Strip store thumbnail transforms. Never request an arbitrary URL from HTML.
fn original(html: &str) -> Option<String> {
    let meta = og_image(html)?;
    let (_, asset) = meta
        .strip_prefix(NINTENDO)?
        .split_once("store/software/switch/")?;
    let (id, key) = asset.split_once('/')?;
    (id.len() == 14
        && id.bytes().all(|c| c.is_ascii_digit())
        && key.len() == 64
        && key.bytes().all(|c| c.is_ascii_hexdigit()))
    .then(|| format!("{NINTENDO}store/software/switch/{asset}"))
}
fn wide(w: u32, h: u32) -> bool {
    w >= 1280 && h >= 720 && w <= 5120 && h <= 2880 && (1.35..=3.4).contains(&(w as f32 / h as f32))
}
/// Network failures that may succeed on the next try (no connection, timeout, 5xx, 429).
fn is_transient(err: &anyhow::Error) -> bool {
    err.chain().any(|cause| {
        cause.downcast_ref::<reqwest::Error>().is_some_and(|e| {
            e.is_timeout()
                || e.is_connect()
                || e.is_request()
                || e.status().is_some_and(|s| {
                    s.is_server_error() || s == reqwest::StatusCode::TOO_MANY_REQUESTS
                })
        })
    })
}

async fn bytes(client: &reqwest::Client, url: &str) -> Result<Vec<u8>> {
    let mut response = client.get(url).send().await?.error_for_status()?;
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(
            data.len() + chunk.len() <= MAX_BYTES,
            "Recurso grande demais"
        );
        data.extend_from_slice(&chunk);
    }
    Ok(data)
}

async fn download(source: &str, path: &Path) -> Result<()> {
    let client = reqwest::Client::builder()
        .https_only(true)
        .timeout(Duration::from_secs(12))
        .build()?;
    let url = if source.starts_with("https://www.nintendo.com/us/store/products/") {
        let html = bytes(&client, source).await?;
        original(&String::from_utf8_lossy(&html)).ok_or_else(|| anyhow::anyhow!("Arte ausente"))?
    } else {
        source.to_owned()
    };
    let data = bytes(&client, &url).await?;
    let reader = image::ImageReader::new(std::io::Cursor::new(&data)).with_guessed_format()?;
    ensure!(
        reader.format()
            == Some(if source.ends_with(".webp") {
                image::ImageFormat::WebP
            } else {
                image::ImageFormat::Jpeg
            }),
        "Formato inesperado"
    );
    let (w, h) = reader.into_dimensions()?;
    ensure!(
        if source == PARTY_COVER {
            w == h && (720..=1600).contains(&w)
        } else {
            wide(w, h)
        },
        "Resolução insuficiente"
    );
    let temp = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let result = async {
        fs::write(&temp, data).await?;
        fs::rename(&temp, path).await
    }
    .await;
    if result.is_err() {
        let _ = fs::remove_file(temp).await;
    }
    Ok(result?)
}

async fn maintain(dir: &Path, keep: &Path) -> Result<()> {
    let mut files = fs::read_dir(dir).await?;
    let mut managed = vec![];
    let mut total = 0;
    while let Some(item) = files.next_entry().await? {
        let p = item.path();
        if !matches!(p.extension().and_then(|s| s.to_str()), Some("jpg" | "webp"))
            || !p
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.len() == 32 && s.bytes().all(|c| c.is_ascii_hexdigit()))
        {
            continue;
        }
        let Ok(m) = item.metadata().await else {
            continue;
        };
        total += m.len();
        if p != keep {
            managed.push((m.modified().unwrap_or(SystemTime::UNIX_EPOCH), p, m.len()));
        }
    }
    managed.sort_by_key(|f| f.0);
    for (_, p, len) in managed {
        if total <= 256 * 1024 * 1024 {
            break;
        }
        if fs::remove_file(p).await.is_ok() {
            total -= len;
        }
    }
    Ok(())
}

#[derive(Default, serde::Serialize)]
pub struct Art {
    pub hero: Option<String>,
    pub card: Option<String>,
}

pub async fn lookup(data: &Path, game: &GameRecord) -> Result<Art> {
    let mut art = Art::default();
    let base = candidate(game);
    if !game.hidden
        && game.provider != GameProviderId::WindowsApp
        && normalize_title(&game.title) == "super mario party jamboree"
    {
        let need_card = game
            .box_art_path
            .as_deref()
            .is_none_or(|p| p.is_empty() || p.starts_with("https://upload.wikimedia.org/"));
        let (hero, card) = tokio::join!(
            async {
                if base.is_some() {
                    cached(data, PARTY_BACKGROUND).await.ok().flatten()
                } else {
                    None
                }
            },
            async {
                if need_card {
                    cached(data, PARTY_COVER).await.ok().flatten()
                } else {
                    None
                }
            }
        );
        art = Art { hero, card };
    }
    if let Some(url) = base.filter(|_| art.hero.is_none()) {
        art.hero = cached(data, &url).await?;
    }
    Ok(art)
}

async fn cached(data: &Path, url: &str) -> Result<Option<String>> {
    let key = format!("{:x}", Sha256::digest(url.as_bytes()));
    let dir = data.join("game-backdrops");
    let extension = if url.ends_with(".webp") {
        "webp"
    } else {
        "jpg"
    };
    let file = dir.join(format!("{}.{extension}", &key[..32]));
    let miss = file.with_extension("miss");
    let _slot = REQUESTS.acquire().await?;
    if !file.is_file() {
        if fs::metadata(&miss)
            .await
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age < Duration::from_secs(6 * 3600))
        {
            return Ok(None);
        }
        fs::create_dir_all(&dir).await?;
        if let Err(err) = download(url, &file).await {
            tracing::debug!("Fundo HD indisponível: {err}");
            // Offline, timeouts and server hiccups must not hide the art for 6 hours.
            if !is_transient(&err) {
                let _ = fs::write(miss, []).await;
            }
            return Ok(None);
        }
        let _ = fs::remove_file(miss).await;
        let _ = maintain(&dir, &file).await;
    }
    Ok(Some(file.to_string_lossy().into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_and_size_failures_are_not_transient() {
        assert!(!is_transient(&anyhow::anyhow!("Formato inesperado")));
        assert!(!is_transient(&anyhow::anyhow!("Resolução insuficiente")));
    }
    #[test]
    fn never_replace_custom_art() {
        let mut g = GameRecord {
            title: "Super Mario Party Jamboree".into(),
            provider: GameProviderId::Emulator,
            ..Default::default()
        };
        assert!(candidate(&g).unwrap().starts_with(NINTENDO));
        g.hero_path = Some("C:/custom.jpg".into());
        assert!(candidate(&g).is_none());
        g.hero_path = None;
        g.banner_path = Some("https://site/image.png".into());
        assert!(candidate(&g).is_none());
    }
    #[test]
    fn steam_upgrades_library_art_only() {
        let mut g = GameRecord {
            provider: GameProviderId::Steam,
            provider_game_id: "730".into(),
            hero_path: Some(r"C:\Steam\appcache\librarycache\730\library_hero.jpg".into()),
            ..Default::default()
        };
        assert_eq!(
            candidate(&g).unwrap(),
            format!("{STEAM}730/library_hero_2x.jpg")
        );
        g.hero_path = Some(r"C:\Steam\userdata\123\config\grid\730_hero.png".into());
        assert!(candidate(&g).is_none());
        g.hero_path = Some(format!("{STEAM}../library_hero.jpg"));
        assert!(candidate(&g).is_none());
    }
    #[test]
    fn require_real_wide_art() {
        assert!(wide(1920, 1080) && wide(3840, 1240));
        assert!(!wide(620, 950) && !wide(1280, 420) && !wide(3600, 3600));
        assert!(original(r#"<meta property="og:image" content="https://wrong.example/store/software/switch/123"/>"#).is_none());
        let asset = format!("store/software/switch/70010000084608/{}", "b".repeat(64));
        assert_eq!(
            original(&format!(
                r#"<meta property="og:image" content="{NINTENDO}w_1200/{asset}"/>"#
            ))
            .unwrap(),
            format!("{NINTENDO}{asset}")
        );
    }
}
