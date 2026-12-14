use crate::models::ThemePreset;
use anyhow::{bail, Context, Result};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Curated built-in themes led by Friendo's signature "Sala & Palco" palette.
pub fn built_in_themes() -> Vec<ThemePreset> {
    vec![
        ThemePreset {
            id: "friendo_sala_palco".into(),
            name: "Friendo Sala & Palco".into(),
            category: "official".into(),
            is_light: false,
            bg_base: "#0a0b0e".into(),
            bg_panel: "#121319".into(),
            bg_surface: "#181921".into(),
            bg_card: "#1f202b".into(),
            accent: "#d9384a".into(),
            accent_soft: "#f05668".into(),
            wine: "#6b1f2e".into(),
            cream: "#f5efe6".into(),
            sage: "#2fd47a".into(),
            wave_color_a: "#6b1f2e".into(),
            wave_color_b: "#d9384a".into(),
            wave_color_c: "#241118".into(),
            particle_color: "#f5efe6".into(),
            wallpaper_path: None,
            bgm_path: None,
            tray_bgm_path: None,
            boot_video_path: None,
            launch_video_path: None,
        },
        ThemePreset {
            id: "ps3_silk_midnight".into(),
            name: "PS3 Silk Midnight".into(),
            category: "official".into(),
            is_light: false,
            bg_base: "#070b14".into(),
            bg_panel: "#0e1526".into(),
            bg_surface: "#151f36".into(),
            bg_card: "#1b2844".into(),
            accent: "#4da3ff".into(),
            accent_soft: "#7ec0ff".into(),
            wine: "#1b3668".into(),
            cream: "#eef4ff".into(),
            sage: "#34d399".into(),
            wave_color_a: "#12326b".into(),
            wave_color_b: "#3b82f6".into(),
            wave_color_c: "#091836".into(),
            particle_color: "#cbe5ff".into(),
            wallpaper_path: None,
            bgm_path: None,
            tray_bgm_path: None,
            boot_video_path: None,
            launch_video_path: None,
        },
        ThemePreset {
            id: "xora_cobalt".into(),
            name: "XOrA Cobalt Wave".into(),
            category: "official".into(),
            is_light: false,
            bg_base: "#080d18".into(),
            bg_panel: "#10182b".into(),
            bg_surface: "#16213a".into(),
            bg_card: "#1e2c4a".into(),
            accent: "#38bdf8".into(),
            accent_soft: "#7dd3fc".into(),
            wine: "#1d4ed8".into(),
            cream: "#f0f9ff".into(),
            sage: "#2dd4bf".into(),
            wave_color_a: "#0369a1".into(),
            wave_color_b: "#38bdf8".into(),
            wave_color_c: "#0c2244".into(),
            particle_color: "#bae6fd".into(),
            wallpaper_path: None,
            bgm_path: None,
            tray_bgm_path: None,
            boot_video_path: None,
            launch_video_path: None,
        },
        ThemePreset {
            id: "sakura_velvet".into(),
            name: "Sakura Velvet".into(),
            category: "official".into(),
            is_light: false,
            bg_base: "#10090e".into(),
            bg_panel: "#1b1018".into(),
            bg_surface: "#261622".into(),
            bg_card: "#321d2d".into(),
            accent: "#f472b6".into(),
            accent_soft: "#f9a8d4".into(),
            wine: "#831843".into(),
            cream: "#fdf2f8".into(),
            sage: "#34d399".into(),
            wave_color_a: "#701a49".into(),
            wave_color_b: "#ec4899".into(),
            wave_color_c: "#2d0e22".into(),
            particle_color: "#fbcfe8".into(),
            wallpaper_path: None,
            bgm_path: None,
            tray_bgm_path: None,
            boot_video_path: None,
            launch_video_path: None,
        },
        ThemePreset {
            id: "emerald_arcade".into(),
            name: "Emerald Arcade".into(),
            category: "official".into(),
            is_light: false,
            bg_base: "#07100c".into(),
            bg_panel: "#0e1c15".into(),
            bg_surface: "#14271e".into(),
            bg_card: "#1b3428".into(),
            accent: "#2fd47a".into(),
            accent_soft: "#6ee7a8".into(),
            wine: "#14533c".into(),
            cream: "#ecfdf5".into(),
            sage: "#34d399".into(),
            wave_color_a: "#065f46".into(),
            wave_color_b: "#10b981".into(),
            wave_color_c: "#0a2a1e".into(),
            particle_color: "#a7f3d0".into(),
            wallpaper_path: None,
            bgm_path: None,
            tray_bgm_path: None,
            boot_video_path: None,
            launch_video_path: None,
        },
        ThemePreset {
            id: "amber_crt_lounge".into(),
            name: "Amber CRT Lounge".into(),
            category: "official".into(),
            is_light: false,
            bg_base: "#110c07".into(),
            bg_panel: "#1c140d".into(),
            bg_surface: "#261c12".into(),
            bg_card: "#332518".into(),
            accent: "#f59e0b".into(),
            accent_soft: "#fbbf24".into(),
            wine: "#78350f".into(),
            cream: "#fffbeb".into(),
            sage: "#4ade80".into(),
            wave_color_a: "#78350f".into(),
            wave_color_b: "#d97706".into(),
            wave_color_c: "#2a1708".into(),
            particle_color: "#fde68a".into(),
            wallpaper_path: None,
            bgm_path: None,
            tray_bgm_path: None,
            boot_video_path: None,
            launch_video_path: None,
        },
        ThemePreset {
            id: "polar_frost_light".into(),
            name: "Polar Frost Light".into(),
            category: "official".into(),
            is_light: true,
            bg_base: "#eef2f7".into(),
            bg_panel: "#f7f9fc".into(),
            bg_surface: "#ffffff".into(),
            bg_card: "#e5ebf3".into(),
            accent: "#c92a3e".into(),
            accent_soft: "#e34a5d".into(),
            wine: "#7a1c2b".into(),
            cream: "#14171f".into(),
            sage: "#16a34a".into(),
            wave_color_a: "#cbd5e1".into(),
            wave_color_b: "#94a3b8".into(),
            wave_color_c: "#e2e8f0".into(),
            particle_color: "#64748b".into(),
            wallpaper_path: None,
            bgm_path: None,
            tray_bgm_path: None,
            boot_video_path: None,
            launch_video_path: None,
        },
    ]
}

pub fn themes_dir(app_data_dir: &Path) -> PathBuf {
    let dir = app_data_dir.join("themes");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Parses an XOrA-compatible `COLOR.txt` file (`KEY=#RRGGBB`, `KEY: #RRGGBB`, or bare `#RRGGBB`).
pub fn parse_color_txt(content: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') && !is_hex_color(trimmed) || trimmed.starts_with("//") {
            continue;
        }
        if is_hex_color(trimmed) {
            map.entry("accent".to_string())
                .or_insert_with(|| normalize_hex(trimmed));
            continue;
        }
        let split = trimmed
            .split_once('=')
            .or_else(|| trimmed.split_once(':'));
        if let Some((k, v)) = split {
            let key = k.trim().to_lowercase();
            let val = v.trim();
            if is_hex_color(val) {
                map.insert(key, normalize_hex(val));
            } else if val.eq_ignore_ascii_case("true") || val.eq_ignore_ascii_case("false") {
                map.insert(key, val.to_lowercase());
            }
        }
    }
    map
}

fn is_hex_color(s: &str) -> bool {
    let stripped = s.strip_prefix('#').unwrap_or(s);
    (stripped.len() == 6 || stripped.len() == 8)
        && stripped.chars().all(|c| c.is_ascii_hexdigit())
}

fn normalize_hex(s: &str) -> String {
    let stripped = s.strip_prefix('#').unwrap_or(s);
    format!("#{}", stripped.to_lowercase())
}

/// Imports an XOrA-compatible `*_THEME.zip` archive (`BG1`, `BG2`, `BGM`, `TrayBgm`,
/// `COLOR.txt`, `BOOT`, `LAUNCH`, `ICON.zip`, `SOUND.zip`) into
/// `%LOCALAPPDATA%\Friendo Launcher\themes\<slug>\` and saves a `theme.json` manifest.
pub fn import_theme_zip(zip_path: &Path, app_data_dir: &Path) -> Result<ThemePreset> {
    let file = std::fs::File::open(zip_path)
        .with_context(|| format!("não foi possível abrir tema {}", zip_path.display()))?;
    let mut archive = zip::ZipArchive::new(file).context("arquivo ZIP de tema inválido")?;

    let raw_name = zip_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Custom_Theme");
    let display_name = raw_name
        .trim_end_matches("_THEME")
        .trim_end_matches("_theme")
        .replace(['_', '-'], " ")
        .trim()
        .to_string();
    let display_name = if display_name.is_empty() {
        "Tema Importado".to_string()
    } else {
        display_name
    };

    let slug: String = display_name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect::<String>()
        .trim_matches('_')
        .to_string();
    let theme_id = format!(
        "imported_{}",
        if slug.is_empty() {
            uuid::Uuid::new_v4().simple().to_string()
        } else {
            slug
        }
    );

    let dest_root = themes_dir(app_data_dir).join(&theme_id);
    if dest_root.exists() {
        let _ = std::fs::remove_dir_all(&dest_root);
    }
    std::fs::create_dir_all(&dest_root)?;

    let mut extracted_files: Vec<PathBuf> = Vec::new();
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let Some(rel_path) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            continue; // Zip-Slip protection
        };
        if entry.is_dir() {
            let _ = std::fs::create_dir_all(dest_root.join(&rel_path));
            continue;
        }
        let target = dest_root.join(&rel_path);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut out_file = std::fs::File::create(&target)?;
        std::io::copy(&mut entry, &mut out_file)?;
        extracted_files.push(target);
    }

    if extracted_files.is_empty() {
        bail!("pacote de tema vazio");
    }

    let mut preset = built_in_themes().into_iter().next().unwrap();
    preset.id = theme_id.clone();
    preset.name = display_name;
    preset.category = "imported".into();

    let mut bg2_fallback: Option<String> = None;

    for path in &extracted_files {
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase();
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase();
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase();
        let path_str = path.to_string_lossy().to_string();

        if file_name == "color.txt" {
            if let Ok(raw) = std::fs::read_to_string(path) {
                apply_color_map(&mut preset, &parse_color_txt(&raw));
            }
        } else if stem == "bg1" {
            preset.wallpaper_path = Some(path_str);
        } else if stem == "bg2" {
            bg2_fallback = Some(path_str);
        } else if stem == "bgm" {
            preset.bgm_path = Some(path_str);
        } else if stem == "traybgm" || stem == "tray_bgm" {
            preset.tray_bgm_path = Some(path_str);
        } else if stem == "boot" || stem == "bootup" {
            preset.boot_video_path = Some(path_str);
        } else if stem == "launch" {
            preset.launch_video_path = Some(path_str);
        } else if stem == "icon" && ext == "zip" {
            let _ = extract_nested_zip(path, &dest_root.join("icons"));
        } else if stem == "sound" && ext == "zip" {
            let _ = extract_nested_zip(path, &dest_root.join("sounds"));
        }
    }

    if preset.wallpaper_path.is_none() {
        preset.wallpaper_path = bg2_fallback;
    }

    let manifest_path = dest_root.join("theme.json");
    let json = serde_json::to_string_pretty(&preset)?;
    std::fs::write(&manifest_path, json)?;

    Ok(preset)
}

fn extract_nested_zip(zip_path: &Path, dest_dir: &Path) -> Result<usize> {
    std::fs::create_dir_all(dest_dir)?;
    let f = std::fs::File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(f)?;
    let mut count = 0usize;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        let target = dest_dir.join(rel);
        if entry.is_dir() {
            let _ = std::fs::create_dir_all(&target);
            continue;
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut buf = Vec::new();
        entry.read_to_end(&mut buf)?;
        std::fs::write(&target, buf)?;
        count += 1;
    }
    Ok(count)
}

fn apply_color_map(preset: &mut ThemePreset, colors: &HashMap<String, String>) {
    if let Some(v) = colors.get("accent").or_else(|| colors.get("primary")) {
        preset.accent = v.clone();
        preset.accent_soft = v.clone();
        preset.wave_color_b = v.clone();
    }
    if let Some(v) = colors.get("bg_base").or_else(|| colors.get("background")) {
        preset.bg_base = v.clone();
    }
    if let Some(v) = colors.get("bg_panel").or_else(|| colors.get("panel")) {
        preset.bg_panel = v.clone();
    }
    if let Some(v) = colors.get("bg_surface").or_else(|| colors.get("surface")) {
        preset.bg_surface = v.clone();
    }
    if let Some(v) = colors.get("bg_card").or_else(|| colors.get("card")) {
        preset.bg_card = v.clone();
    }
    if let Some(v) = colors.get("wine").or_else(|| colors.get("secondary")) {
        preset.wine = v.clone();
        preset.wave_color_a = v.clone();
    }
    if let Some(v) = colors.get("wave_a").or_else(|| colors.get("wave1")) {
        preset.wave_color_a = v.clone();
    }
    if let Some(v) = colors.get("wave_b").or_else(|| colors.get("wave2")) {
        preset.wave_color_b = v.clone();
    }
    if let Some(v) = colors.get("wave_c").or_else(|| colors.get("wave3")) {
        preset.wave_color_c = v.clone();
    }
    if let Some(v) = colors.get("particles").or_else(|| colors.get("particle_color")) {
        preset.particle_color = v.clone();
    }
    if let Some(v) = colors.get("is_light").or_else(|| colors.get("light")) {
        preset.is_light = v == "true";
    }
}

/// Lists built-in themes followed by all imported custom themes found under `app_data_dir/themes/`.
pub fn list_all_themes(app_data_dir: &Path) -> Vec<ThemePreset> {
    let mut out = built_in_themes();
    let dir = themes_dir(app_data_dir);
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let manifest = entry.path().join("theme.json");
            if manifest.is_file() {
                if let Ok(raw) = std::fs::read_to_string(&manifest) {
                    if let Ok(theme) = serde_json::from_str::<ThemePreset>(&raw) {
                        out.push(theme);
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    #[test]
    fn import_xora_compatible_theme_zip_extracts_all_assets_and_nested_zips() {
        let tmp = std::env::temp_dir().join(format!("friendo_theme_test_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();

        // Build nested ICON.zip and SOUND.zip in memory
        let mut icon_buf = std::io::Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut icon_buf);
            zw.start_file("games.png", SimpleFileOptions::default()).unwrap();
            zw.write_all(b"PNGDATA").unwrap();
            zw.finish().unwrap();
        }
        let mut sound_buf = std::io::Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut sound_buf);
            zw.start_file("nav.wav", SimpleFileOptions::default()).unwrap();
            zw.write_all(b"WAVDATA").unwrap();
            zw.finish().unwrap();
        }

        // Build Neon_Synth_THEME.zip
        let zip_path = tmp.join("Neon_Synth_THEME.zip");
        {
            let f = std::fs::File::create(&zip_path).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            let opts = SimpleFileOptions::default();

            zw.start_file("BG1.png", opts).unwrap();
            zw.write_all(b"BG1").unwrap();
            zw.start_file("BG2.png", opts).unwrap();
            zw.write_all(b"BG2").unwrap();
            zw.start_file("BGM.mp3", opts).unwrap();
            zw.write_all(b"BGM").unwrap();
            zw.start_file("TrayBgm.ogg", opts).unwrap();
            zw.write_all(b"TRAY").unwrap();
            zw.start_file("BOOT.mp4", opts).unwrap();
            zw.write_all(b"BOOT").unwrap();
            zw.start_file("LAUNCH.mp4", opts).unwrap();
            zw.write_all(b"LAUNCH").unwrap();
            zw.start_file("COLOR.txt", opts).unwrap();
            zw.write_all(b"accent=#ff22aa\nbackground=#0b0514\n").unwrap();
            zw.start_file("ICON.zip", opts).unwrap();
            zw.write_all(&icon_buf.into_inner()).unwrap();
            zw.start_file("SOUND.zip", opts).unwrap();
            zw.write_all(&sound_buf.into_inner()).unwrap();
            zw.finish().unwrap();
        }

        let imported = import_theme_zip(&zip_path, &tmp).unwrap();
        assert_eq!(imported.id, "imported_neon_synth");
        assert_eq!(imported.name, "Neon Synth");
        assert_eq!(imported.accent, "#ff22aa");
        assert_eq!(imported.bg_base, "#0b0514");
        assert!(imported.wallpaper_path.as_deref().unwrap().ends_with("BG1.png"));
        assert!(imported.bgm_path.as_deref().unwrap().ends_with("BGM.mp3"));
        assert!(imported.tray_bgm_path.as_deref().unwrap().ends_with("TrayBgm.ogg"));
        assert!(imported.boot_video_path.as_deref().unwrap().ends_with("BOOT.mp4"));
        assert!(imported.launch_video_path.as_deref().unwrap().ends_with("LAUNCH.mp4"));

        // Nested zips unpacked cleanly
        let theme_dir = tmp.join("themes").join("imported_neon_synth");
        assert!(theme_dir.join("icons").join("games.png").is_file());
        assert!(theme_dir.join("sounds").join("nav.wav").is_file());

        // Listed in list_all_themes
        let all = list_all_themes(&tmp);
        assert!(all.iter().any(|t| t.id == "imported_neon_synth"));

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
