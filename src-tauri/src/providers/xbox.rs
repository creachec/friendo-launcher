use crate::models::{GameProviderId, GameRecord};
use crate::providers::win_util;
use anyhow::{anyhow, Result};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::process::Command;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct ParsedMsGameConfig {
    pub identity_name: String,
    pub display_name: String,
    pub publisher: Option<String>,
    pub store_id: Option<String>,
    pub title_id: Option<String>,
    pub exe_name: String,
    pub exe_id: String,
}

#[derive(Debug, Clone, Default)]
pub struct XboxStoreMetadata {
    pub title: Option<String>,
    pub description: Option<String>,
    pub developer: Option<String>,
    pub release_year: Option<String>,
    pub genres: Vec<String>,
    pub poster_url: Option<String>,
    pub hero_url: Option<String>,
    pub logo_url: Option<String>,
    pub screenshots: Vec<String>,
}

/// Returns `true` only for active GamingServices `{VolumeGUID}#{PackageGUID}` keys,
/// rejecting plain PFN ghost entries (`GameSave` / `GameSaveTrackDelete` of uninstalled games).
pub fn is_active_volume_package_key(subkey_name: &str) -> bool {
    subkey_name.starts_with('{') && subkey_name.contains("}#{") && subkey_name.ends_with('}')
}

/// Computes MSIX `PackageFamilyName` (`Name_PublisherId`) from `PackageFullName`
/// (`Name_Version_Arch_ResourceId_PublisherId`).
pub fn package_family_name_from_full(full_name: &str) -> Option<String> {
    let trimmed = full_name.trim();
    let name = trimmed.split('_').next()?.trim();
    let publisher_id = trimmed.rsplit('_').next()?.trim();
    if name.is_empty() || publisher_id.is_empty() || name == trimmed {
        return None;
    }
    Some(format!("{name}_{publisher_id}"))
}

/// Resolves the best human-readable Xbox display title, filtering out `ms-resource:*` tokens.
pub fn choose_xbox_display_name(
    override_name: Option<&str>,
    default_name: Option<&str>,
    fallback_pkg: &str,
) -> String {
    for cand in [override_name, default_name].into_iter().flatten() {
        let t = cand.trim();
        if !t.is_empty() && !t.to_lowercase().starts_with("ms-resource:") {
            return t.to_string();
        }
    }
    fallback_pkg
        .split('_')
        .next()
        .unwrap_or(fallback_pkg)
        .to_string()
}

/// Parses `.GamingRoot` binary header (`"RGBX"` + u32 version + UTF-16LE directory name).
pub fn parse_gaming_root_bytes(bytes: &[u8]) -> Option<String> {
    if bytes.len() < 10 || &bytes[0..4] != b"RGBX" {
        return None;
    }
    let payload = &bytes[8..];
    let mut u16s = Vec::with_capacity(payload.len() / 2);
    for chunk in payload.chunks_exact(2) {
        let code = u16::from_le_bytes([chunk[0], chunk[1]]);
        if code == 0 {
            break;
        }
        u16s.push(code);
    }
    let s = String::from_utf16(&u16s).ok()?;
    let trimmed = s.trim().trim_matches('\\').to_string();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

/// Parses a `MicrosoftGame.config` XML file, automatically rejecting DLC packages
/// (`TargetDeviceFamilyForDLC` or missing `<Executable>`).
pub fn parse_microsoft_game_config(xml: &str) -> Option<ParsedMsGameConfig> {
    let doc = roxmltree::Document::parse(xml).ok()?;

    // Filter out DLC packages (e.g., Starfield Old Mars)
    if doc
        .descendants()
        .any(|n| n.has_tag_name("TargetDeviceFamilyForDLC"))
    {
        return None;
    }

    let mut exe_name = String::new();
    let mut exe_id = String::new();
    let mut override_name: Option<String> = None;

    for node in doc.descendants() {
        if node.has_tag_name("Executable") {
            if let Some(name) = node.attribute("Name") {
                if !name.trim().is_empty() {
                    exe_name = name.trim().to_string();
                    exe_id = node
                        .attribute("Id")
                        .unwrap_or("Game")
                        .trim()
                        .to_string();
                    override_name = node
                        .attribute("OverrideDisplayName")
                        .map(|s| s.to_string());
                    break;
                }
            }
        }
    }
    if exe_name.is_empty() {
        return None;
    }

    let identity_name = doc
        .descendants()
        .find(|n| n.has_tag_name("Identity"))
        .and_then(|n| n.attribute("Name"))
        .unwrap_or("")
        .trim()
        .to_string();

    let visuals = doc
        .descendants()
        .find(|n| n.has_tag_name("ShellVisuals"));
    let default_name = visuals.and_then(|n| n.attribute("DefaultDisplayName"));
    let publisher = visuals
        .and_then(|n| n.attribute("PublisherDisplayName"))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let store_id = doc
        .descendants()
        .find(|n| n.has_tag_name("StoreId"))
        .and_then(|n| n.text())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let title_id = doc
        .descendants()
        .find(|n| n.has_tag_name("TitleId"))
        .and_then(|n| n.text())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let display_name = choose_xbox_display_name(
        override_name.as_deref(),
        default_name,
        if !identity_name.is_empty() {
            &identity_name
        } else {
            &exe_name
        },
    );

    Some(ParsedMsGameConfig {
        identity_name,
        display_name,
        publisher,
        store_id,
        title_id,
        exe_name,
        exe_id,
    })
}

/// Enumerates `FOLDERID_AppsFolder` via COM to map lowercase `PackageFamilyName -> exact AUMID`.
#[cfg(windows)]
pub fn enumerate_apps_folder_aumids() -> HashMap<String, String> {
    use windows::core::{Interface, GUID};
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Com::{
        CoInitializeEx, CoTaskMemFree, CoUninitialize, IBindCtx, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;
    use windows::Win32::UI::Shell::{
        BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, IShellItem2,
        SHGetKnownFolderItem, KF_FLAG_DEFAULT,
    };

    const PKEY_APP_USER_MODEL_ID: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
        pid: 5,
    };

    let mut map = HashMap::new();
    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let need_uninit = hr.is_ok();

        if let Ok(folder) = SHGetKnownFolderItem::<_, IShellItem>(
            &FOLDERID_AppsFolder,
            KF_FLAG_DEFAULT,
            HANDLE::default(),
        ) {
            if let Ok(enum_items) =
                folder.BindToHandler::<_, IEnumShellItems>(None::<&IBindCtx>, &BHID_EnumItems)
            {
                loop {
                    let mut batch: [Option<IShellItem>; 1] = [None];
                    let mut fetched = 0u32;
                    if enum_items.Next(&mut batch, Some(&mut fetched)).is_err() || fetched == 0 {
                        break;
                    }
                    if let Some(item) = batch[0].take() {
                        if let Ok(item2) = item.cast::<IShellItem2>() {
                            if let Ok(pwstr) = item2.GetString(&PKEY_APP_USER_MODEL_ID) {
                                if let Ok(aumid) = pwstr.to_string() {
                                    if let Some((pfn, _)) = aumid.split_once('!') {
                                        map.entry(pfn.to_lowercase()).or_insert(aumid);
                                    }
                                }
                                CoTaskMemFree(Some(pwstr.0 as *const core::ffi::c_void));
                            }
                        }
                    }
                }
            }
        }

        if need_uninit {
            CoUninitialize();
        }
    }
    map
}

#[cfg(not(windows))]
pub fn enumerate_apps_folder_aumids() -> HashMap<String, String> {
    HashMap::new()
}

/// Scans Xbox / PC Game Pass games using the zero-UAC Windows 11 GamingServices pipeline
/// plus `.GamingRoot` / `MicrosoftGame.config` fallback.
pub fn scan_xbox_games() -> Result<(Vec<GameRecord>, Vec<String>)> {
    let mut games = Vec::new();
    let warnings = Vec::new();
    let mut seen_pfns: HashSet<String> = HashSet::new();
    let mut seen_store_ids: HashSet<String> = HashSet::new();

    let apps_folder_aumids = enumerate_apps_folder_aumids();

    // 1. Active GamingServices PackageRepository\Root ({Vol}#{Pkg}) joined with GameConfig & Metadata
    let root_base = r"SOFTWARE\Microsoft\GamingServices\PackageRepository\Root";
    for vol_pkg_key in win_util::reg_enum_subkeys_hklm(root_base) {
        if !is_active_volume_package_key(&vol_pkg_key) {
            continue;
        }
        let vol_pkg_path = format!(r"{root_base}\{vol_pkg_key}");
        let meta_path = format!(
            r"SOFTWARE\Microsoft\GamingServices\PackageRepository\Metadata\{vol_pkg_key}"
        );
        let last_session_ms = win_util::reg_read_u64_hklm(&meta_path, "LastSessionTimeMs")
            .unwrap_or(0);
        let last_activation_ms = win_util::reg_read_u64_hklm(&meta_path, "LastActivationTime")
            .and_then(win_util::filetime_to_unix_ms);

        for leaf in win_util::reg_enum_subkeys_hklm(&vol_pkg_path) {
            let leaf_path = format!(r"{vol_pkg_path}\{leaf}");
            let Some(pkg_full_name) = win_util::reg_read_string_hklm(&leaf_path, "Package") else {
                continue;
            };
            if pkg_full_name.trim().is_empty() {
                continue;
            }
            let install_root = win_util::reg_read_string_hklm(&leaf_path, "Root")
                .map(|r| r.trim_start_matches(r"\\?\").to_string());

            let gc_base = format!(
                r"SOFTWARE\Microsoft\GamingServices\GameConfig\{pkg_full_name}"
            );
            let exe_key = format!(r"{gc_base}\Executable\00000000");

            // Require Executable\00000000 -> eliminates DLC packages like Old Mars!
            if !win_util::reg_key_exists_hklm(&exe_key) {
                continue;
            }
            let exe_name = win_util::reg_read_string_hklm(&exe_key, "Name").unwrap_or_default();
            if exe_name.trim().is_empty() {
                continue;
            }
            let exe_id = win_util::reg_read_string_hklm(&exe_key, "Id").unwrap_or_default();
            let override_name = win_util::reg_read_string_hklm(&exe_key, "OverrideDisplayName");

            let visuals_key = format!(r"{gc_base}\ShellVisuals");
            let default_name =
                win_util::reg_read_string_hklm(&visuals_key, "DefaultDisplayName");
            let publisher =
                win_util::reg_read_string_hklm(&visuals_key, "PublisherDisplayName");

            let store_id = win_util::reg_read_string_hklm(&gc_base, "StoreId")
                .filter(|s| !s.trim().is_empty());
            let title_id = win_util::reg_read_string_hklm(&gc_base, "TitleId")
                .or_else(|| {
                    win_util::reg_read_u32_hklm(&gc_base, "TitleId").map(|v| v.to_string())
                })
                .filter(|s| !s.trim().is_empty());

            let Some(pfn) = package_family_name_from_full(&pkg_full_name) else {
                continue;
            };
            let pfn_lower = pfn.to_lowercase();
            if !seen_pfns.insert(pfn_lower.clone()) {
                continue;
            }
            if let Some(ref sid) = store_id {
                seen_store_ids.insert(sid.to_lowercase());
            }

            let aumid = if !exe_id.trim().is_empty() {
                format!("{pfn}!{}", exe_id.trim())
            } else if let Some(found) = apps_folder_aumids.get(&pfn_lower) {
                found.clone()
            } else {
                format!("{pfn}!App")
            };

            let title = choose_xbox_display_name(
                override_name.as_deref(),
                default_name.as_deref(),
                &pkg_full_name,
            );

            let mut rec = win_util::base_game_record(
                format!("xbox:{pfn}"),
                GameProviderId::Xbox,
                aumid.clone(),
                "pc_xbox",
                "Xbox / Game Pass",
                title,
            );
            rec.install_dir = install_root.clone();
            rec.executable_path = Some(match &install_root {
                Some(r) => Path::new(r).join(&exe_name).to_string_lossy().into_owned(),
                None => exe_name.clone(),
            });
            rec.aumid = Some(aumid.clone());
            rec.launch_uri = Some(format!("shell:AppsFolder\\{aumid}"));
            rec.store_id = store_id;
            rec.title_id = title_id;
            rec.developer = publisher;
            rec.play_time_ms = last_session_ms;
            rec.last_played_at = last_activation_ms;

            games.push(rec);
        }
    }

    // 2. `.GamingRoot` Fallback Scan across fixed drives (`C:\`, `D:\`, `E:\`, ...)
    for drive in 'C'..='Z' {
        let gaming_root_file = PathBuf::from(format!(r"{drive}:\.GamingRoot"));
        if !gaming_root_file.is_file() {
            continue;
        }
        let Ok(bytes) = fs::read(&gaming_root_file) else {
            continue;
        };
        let Some(rel_dir) = parse_gaming_root_bytes(&bytes) else {
            continue;
        };
        let root_dir = PathBuf::from(format!(r"{drive}:\{rel_dir}"));
        if !root_dir.is_dir() {
            continue;
        }
        scan_gaming_root_configs(
            &root_dir,
            &apps_folder_aumids,
            &mut seen_pfns,
            &mut seen_store_ids,
            &mut games,
        );
    }

    Ok((games, warnings))
}

fn scan_gaming_root_configs(
    root_dir: &Path,
    apps_folder_aumids: &HashMap<String, String>,
    seen_pfns: &mut HashSet<String>,
    seen_store_ids: &mut HashSet<String>,
    games: &mut Vec<GameRecord>,
) {
    let Ok(level1) = fs::read_dir(root_dir) else {
        return;
    };
    for entry in level1.flatten() {
        let dir1 = entry.path();
        if !dir1.is_dir() {
            continue;
        }
        // Check `<GameDir>\MicrosoftGame.config` and `<GameDir>\Content\MicrosoftGame.config`
        let candidate_dirs = [dir1.clone(), dir1.join("Content")];
        for cdir in candidate_dirs {
            let Some(cfg_path) = find_microsoft_game_config(&cdir) else {
                continue;
            };
            let Ok(xml) = fs::read_to_string(&cfg_path) else {
                continue;
            };
            let Some(parsed) = parse_microsoft_game_config(&xml) else {
                continue;
            };
            if let Some(ref sid) = parsed.store_id {
                if seen_store_ids.contains(&sid.to_lowercase()) {
                    break;
                }
            }
            // Check if identity already covered by GamingServices registry scan
            let id_lower = parsed.identity_name.to_lowercase();
            if !id_lower.is_empty()
                && seen_pfns
                    .iter()
                    .any(|pfn| pfn.starts_with(&format!("{id_lower}_")))
            {
                break;
            }

            // Try matching an AUMID from AppsFolder by identity prefix
            let matched_aumid = if !id_lower.is_empty() {
                apps_folder_aumids
                    .iter()
                    .find(|(pfn, _)| pfn.starts_with(&format!("{id_lower}_")))
                    .map(|(_, aumid)| aumid.clone())
            } else {
                None
            };

            let provider_gid = matched_aumid
                .clone()
                .or_else(|| parsed.store_id.clone())
                .unwrap_or_else(|| parsed.identity_name.clone());
            if provider_gid.is_empty() {
                break;
            }

            if let Some(ref sid) = parsed.store_id {
                seen_store_ids.insert(sid.to_lowercase());
            }
            if !id_lower.is_empty() {
                seen_pfns.insert(id_lower);
            }

            let exe_full = cdir.join(&parsed.exe_name);
            let mut rec = win_util::base_game_record(
                format!("xbox:{}", provider_gid),
                GameProviderId::Xbox,
                provider_gid,
                "pc_xbox",
                "Xbox / Game Pass",
                parsed.display_name,
            );
            rec.install_dir = Some(cdir.to_string_lossy().into_owned());
            rec.executable_path = Some(exe_full.to_string_lossy().into_owned());
            rec.aumid = matched_aumid.clone();
            rec.launch_uri = matched_aumid.map(|a| format!("shell:AppsFolder\\{a}"));
            rec.store_id = parsed.store_id;
            rec.title_id = parsed.title_id;
            rec.developer = parsed.publisher;

            games.push(rec);
            break;
        }
    }
}

fn find_microsoft_game_config(dir: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        if let Some(name) = entry.file_name().to_str() {
            if name.eq_ignore_ascii_case("MicrosoftGame.config") {
                return Some(entry.path());
            }
        }
    }
    None
}

/// Launches an Xbox / PC Game Pass title via COM `IApplicationActivationManager::ActivateApplication`
/// returning its PID directly, falling back to `explorer.exe shell:AppsFolder\<AUMID>`.
pub fn launch_xbox_game(game: &GameRecord) -> Result<Option<u32>> {
    let aumid = game
        .aumid
        .as_deref()
        .or_else(|| {
            game.launch_uri
                .as_deref()
                .and_then(|u| u.strip_prefix("shell:AppsFolder\\"))
        })
        .ok_or_else(|| anyhow!("{}", crate::i18n::msg_params("err.provider.xbox_missing_aumid", serde_json::json!({ "title": game.title }))))?;

    #[cfg(windows)]
    {
        if let Ok(pid) = activate_via_com(aumid) {
            return Ok(Some(pid));
        }
        // Fallback: explorer.exe shell:AppsFolder\<AUMID>
        Command::new("explorer.exe")
            .arg(format!("shell:AppsFolder\\{aumid}"))
            .spawn()?;
        return Ok(None);
    }

    #[cfg(not(windows))]
    {
        let _ = aumid;
        Err(anyhow!("{}", crate::i18n::msg("err.provider.xbox_windows_only")))
    }
}

#[cfg(windows)]
fn activate_via_com(aumid: &str) -> Result<u32> {
    use windows::core::{IUnknown, PCWSTR};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_LOCAL_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        ApplicationActivationManager, IApplicationActivationManager, AO_NONE,
    };

    let wide: Vec<u16> = aumid.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let need_uninit = hr.is_ok();
        let res = (|| -> Result<u32> {
            let mgr: IApplicationActivationManager = CoCreateInstance(
                &ApplicationActivationManager,
                None::<&IUnknown>,
                CLSCTX_LOCAL_SERVER,
            )?;
            let pid = mgr.ActivateApplication(PCWSTR(wide.as_ptr()), PCWSTR::null(), AO_NONE)?;
            Ok(pid)
        })();
        if need_uninit {
            CoUninitialize();
        }
        res
    }
}

/// Preferred DisplayCatalog `languages` query order for the active launcher locale.
pub fn display_catalog_languages(locale: &str) -> &'static str {
    if crate::i18n::is_english(locale) {
        "en-US,pt-BR"
    } else {
        "pt-BR,en-US"
    }
}

pub fn display_catalog_url(store_id: &str, locale: &str) -> String {
    format!(
        "https://displaycatalog.mp.microsoft.com/v7.0/products?bigIds={}&market=BR&languages={}",
        win_util::url_encode_component(store_id.trim()),
        display_catalog_languages(locale),
    )
}

/// Queries the keyless Microsoft Store DisplayCatalog API for official Poster, SuperHeroArt,
/// Logo, Screenshots, Synopsis, Genres, and Release Year!
pub async fn fetch_display_catalog_metadata(
    store_id: &str,
    locale: &str,
) -> Result<Option<XboxStoreMetadata>> {
    let trimmed = store_id.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let url = display_catalog_url(trimmed, locale);
    let client = reqwest::Client::builder()
        .user_agent("FriendoLauncher/1.0")
        .timeout(Duration::from_secs(12))
        .build()?;
    let resp = client.get(&url).send().await?;
    if !resp.status().is_success() {
        return Ok(None);
    }
    let json: serde_json::Value = resp.json().await?;
    Ok(parse_display_catalog_json(&json))
}

pub fn parse_display_catalog_json(json: &serde_json::Value) -> Option<XboxStoreMetadata> {
    let product = json.get("Products")?.as_array()?.first()?;
    let loc = product.get("LocalizedProperties")?.as_array()?.first()?;

    let mut meta = XboxStoreMetadata::default();
    meta.title = loc
        .get("ProductTitle")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    meta.description = loc
        .get("ShortDescription")
        .or_else(|| loc.get("ProductDescription"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    meta.developer = loc
        .get("DeveloperName")
        .or_else(|| loc.get("PublisherName"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    if let Some(images) = loc.get("Images").and_then(|v| v.as_array()) {
        for img in images {
            let purpose = img
                .get("ImagePurpose")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let Some(raw_uri) = img.get("Uri").and_then(|v| v.as_str()) else {
                continue;
            };
            let uri = normalize_store_image_url(raw_uri);
            match purpose {
                "Poster" => {
                    meta.poster_url = Some(uri);
                }
                "BoxArt" | "BrandedKeyArt" => {
                    if meta.poster_url.is_none() {
                        meta.poster_url = Some(uri);
                    }
                }
                "SuperHeroArt" => {
                    meta.hero_url = Some(uri);
                }
                "TitledHeroArt" | "FeaturePromotionalSquareArt" => {
                    if meta.hero_url.is_none() {
                        meta.hero_url = Some(uri);
                    }
                }
                "Logo" | "Tile" => {
                    if meta.logo_url.is_none() || purpose == "Logo" {
                        meta.logo_url = Some(uri);
                    }
                }
                "Screenshot" => {
                    if meta.screenshots.len() < 8 {
                        meta.screenshots.push(uri);
                    }
                }
                _ => {}
            }
        }
    }

    if let Some(props) = product.get("Properties") {
        if let Some(cat) = props.get("Category").and_then(|v| v.as_str()) {
            if !cat.trim().is_empty() {
                meta.genres.push(cat.trim().to_string());
            }
        }
        if let Some(cats) = props.get("Categories").and_then(|v| v.as_array()) {
            for c in cats {
                if let Some(s) = c.as_str() {
                    if !s.trim().is_empty() && !meta.genres.iter().any(|g| g.eq_ignore_ascii_case(s)) {
                        meta.genres.push(s.trim().to_string());
                    }
                }
            }
        }
    }

    if let Some(mp) = product
        .get("MarketProperties")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
    {
        if let Some(rel) = mp.get("OriginalReleaseDate").and_then(|v| v.as_str()) {
            if rel.len() >= 4 {
                meta.release_year = Some(rel[0..4].to_string());
            }
        }
    }

    Some(meta)
}

fn normalize_store_image_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with("//") {
        format!("https:{trimmed}")
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_gaming_services_ghost_keys_and_computes_pfn() {
        assert!(is_active_volume_package_key(
            "{A89ECE52-7E8E-444F-BBD0-C68B76C2ECA4}#{15683232-6068-4DFE-A18B-BCD6644DE569}"
        ));
        // Plain PFN ghost keys from GameSave must be rejected
        assert!(!is_active_volume_package_key(
            "GSCGameWorld.S.T.A.L.K.E.R.2HeartofChernobyl_6fr1t1rwfarwt"
        ));
        assert!(!is_active_volume_package_key(
            "HelloGames.NoMansSky_bs190hzg1sesy"
        ));

        assert_eq!(
            package_family_name_from_full(
                "KeplerInteractive.Expedition33_1.5.1.0_x64__ymj30pw7xe604"
            )
            .as_deref(),
            Some("KeplerInteractive.Expedition33_ymj30pw7xe604")
        );

        // Must ignore ms-resource:* OverrideDisplayName!
        assert_eq!(
            choose_xbox_display_name(
                Some("ms-resource:AppDisplayName"),
                Some("Clair Obscur: Expedition 33"),
                "KeplerInteractive.Expedition33_1.5.1.0_x64__ymj30pw7xe604"
            ),
            "Clair Obscur: Expedition 33"
        );
    }

    #[test]
    fn parses_gaming_root_and_filters_xbox_dlc_config() {
        // RGBX + version u32(1) + UTF-16LE "GAMEPASS\0"
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RGBX");
        bytes.extend_from_slice(&1u32.to_le_bytes());
        for u in "GAMEPASS\0".encode_utf16() {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        assert_eq!(parse_gaming_root_bytes(&bytes).as_deref(), Some("GAMEPASS"));

        let dlc_xml = r#"
        <Game configVersion="1">
            <Identity Name="BethesdaSoftworks.PGPreorderContentwPkg" />
            <TargetDeviceFamilyForDLC>PC</TargetDeviceFamilyForDLC>
            <ShellVisuals DefaultDisplayName="Old Mars" />
        </Game>"#;
        assert!(parse_microsoft_game_config(dlc_xml).is_none());

        let game_xml = r#"
        <Game configVersion="1">
            <Identity Name="BethesdaSoftworks.ProjectGold" />
            <StoreId>9NCJSXWZTP88</StoreId>
            <TitleId>2079794073</TitleId>
            <ExecutableList>
                <Executable Name="Starfield.exe" Id="Game" />
            </ExecutableList>
            <ShellVisuals DefaultDisplayName="Starfield" PublisherDisplayName="Bethesda Softworks" />
        </Game>"#;
        let parsed = parse_microsoft_game_config(game_xml).unwrap();
        assert_eq!(parsed.display_name, "Starfield");
        assert_eq!(parsed.store_id.as_deref(), Some("9NCJSXWZTP88"));
        assert_eq!(parsed.title_id.as_deref(), Some("2079794073"));
        assert_eq!(parsed.exe_name, "Starfield.exe");
        assert_eq!(parsed.exe_id, "Game");
    }

    #[test]
    fn parses_display_catalog_json() {
        let sample = serde_json::json!({
            "Products": [{
                "LocalizedProperties": [{
                    "ProductTitle": "Clair Obscur: Expedition 33",
                    "ShortDescription": "Um RPG por turnos reativo.",
                    "DeveloperName": "Sandfall Interactive",
                    "Images": [
                        { "ImagePurpose": "Poster", "Uri": "//store-images.s-microsoft.com/poster.jpg" },
                        { "ImagePurpose": "SuperHeroArt", "Uri": "//store-images.s-microsoft.com/hero.jpg" },
                        { "ImagePurpose": "Logo", "Uri": "//store-images.s-microsoft.com/logo.png" }
                    ]
                }],
                "Properties": { "Category": "Role playing" },
                "MarketProperties": [{ "OriginalReleaseDate": "2025-04-24T00:00:00Z" }]
            }]
        });
        let meta = parse_display_catalog_json(&sample).unwrap();
        assert_eq!(meta.poster_url.as_deref(), Some("https://store-images.s-microsoft.com/poster.jpg"));
        assert_eq!(meta.hero_url.as_deref(), Some("https://store-images.s-microsoft.com/hero.jpg"));
        assert_eq!(meta.release_year.as_deref(), Some("2025"));
    }

    #[test]
    fn display_catalog_url_respects_locale_and_keeps_br_market() {
        let pt_url = display_catalog_url("9NCJSXWZTP88", "pt-BR");
        assert!(pt_url.contains("market=BR"), "{pt_url}");
        assert!(pt_url.contains("languages=pt-BR,en-US"), "{pt_url}");

        let en_url = display_catalog_url("9NCJSXWZTP88", "en");
        assert!(en_url.contains("market=BR"), "{en_url}");
        assert!(en_url.contains("languages=en-US,pt-BR"), "{en_url}");
    }
}
