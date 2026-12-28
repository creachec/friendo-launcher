use crate::models::{NetplayPeer, NetplayRoom};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

const ROOM_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TailscaleStatus {
    pub installed: bool,
    pub running: bool,
    pub self_ip: Option<String>,
    pub self_name: Option<String>,
    pub peers: Vec<NetplayPeer>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireGuardTunnelSpec {
    pub room_code: String,
    pub local_ip: String,
    pub subnet: String,
    pub listen_port: u16,
    pub relay_endpoint: String,
    pub config_text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompatibilityReport {
    pub compatible: bool,
    /// `"matched"` | `"mismatch"` | `"unknown"`
    pub hash_match: String,
    pub emulator_match: bool,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmulatorNetplayLaunch {
    pub emulator_id: String,
    pub args: Vec<String>,
    pub notes: String,
    pub patched_config_path: Option<String>,
}

/// Generates an unambiguous 8-character Friendo Play room code formatted as `ABCD-1234`.
pub fn generate_room_code() -> String {
    let bytes = *uuid::Uuid::new_v4().as_bytes();
    let mut chars = Vec::with_capacity(8);
    for b in bytes.iter().take(8) {
        let idx = (*b as usize) % ROOM_ALPHABET.len();
        chars.push(ROOM_ALPHABET[idx] as char);
    }
    format!(
        "{}{}{}{}-{}{}{}{}",
        chars[0], chars[1], chars[2], chars[3], chars[4], chars[5], chars[6], chars[7]
    )
}

/// Validates and normalizes a user-typed room code into `XXXX-XXXX`.
pub fn normalize_room_code(raw: &str) -> Result<String> {
    let alnum: String = raw
        .trim()
        .to_uppercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    if alnum.len() != 8 {
        bail!("{}", crate::i18n::msg("err.netplay.room_code_format"));
    }
    Ok(format!("{}-{}", &alnum[..4], &alnum[4..]))
}

#[derive(Debug, Deserialize)]
struct TsStatusJson {
    #[serde(rename = "BackendState")]
    backend_state: Option<String>,
    #[serde(rename = "Self")]
    self_node: Option<TsNodeJson>,
    #[serde(rename = "Peer")]
    peers: Option<HashMap<String, TsNodeJson>>,
}

#[derive(Debug, Deserialize)]
struct TsNodeJson {
    #[serde(rename = "HostName")]
    host_name: Option<String>,
    #[serde(rename = "TailscaleIPs")]
    tailscale_ips: Option<Vec<String>>,
    #[serde(rename = "Online")]
    online: Option<bool>,
}

/// Detects local Tailscale CLI, running state, IPv4 (`100.x.y.z`), and online peers via `tailscale status --json`.
pub async fn detect_tailscale_status() -> TailscaleStatus {
    let candidates = [
        PathBuf::from(r"C:\Program Files\Tailscale\tailscale.exe"),
        PathBuf::from("tailscale"),
    ];

    for bin in &candidates {
        let mut cmd = tokio::process::Command::new(bin);
        cmd.args(["status", "--json"]);
        // If the timeout below fires, dropping the future must also end a hung tailscale.exe.
        cmd.kill_on_drop(true);
        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let Ok(Ok(output)) = tokio::time::timeout(Duration::from_secs(4), cmd.output()).await else {
            continue;
        };
        if !output.status.success() {
            return TailscaleStatus {
                installed: true,
                running: false,
                self_ip: None,
                self_name: None,
                peers: Vec::new(),
            };
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        return parse_tailscale_status_json(&stdout);
    }

    TailscaleStatus::default()
}

pub fn parse_tailscale_status_json(json_str: &str) -> TailscaleStatus {
    let Ok(parsed) = serde_json::from_str::<TsStatusJson>(json_str) else {
        return TailscaleStatus {
            installed: true,
            running: false,
            self_ip: None,
            self_name: None,
            peers: Vec::new(),
        };
    };

    let running = parsed
        .backend_state
        .as_deref()
        .map(|s| s.eq_ignore_ascii_case("Running"))
        .unwrap_or(false);

    let self_ip = parsed.self_node.as_ref().and_then(|n| first_ipv4(&n.tailscale_ips));
    let self_name = parsed
        .self_node
        .as_ref()
        .and_then(|n| n.host_name.clone());

    let mut peers = Vec::new();
    if let Some(map) = parsed.peers {
        for node in map.values() {
            if !node.online.unwrap_or(false) {
                continue;
            }
            if let Some(ip) = first_ipv4(&node.tailscale_ips) {
                peers.push(NetplayPeer {
                    name: node.host_name.clone().unwrap_or_else(|| ip.clone()),
                    virtual_ip: ip,
                    hash_match: "unknown".into(),
                    ping_ms: None,
                });
            }
        }
    }
    peers.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));

    TailscaleStatus {
        installed: true,
        running,
        self_ip,
        self_name,
        peers,
    }
}

fn first_ipv4(ips: &Option<Vec<String>>) -> Option<String> {
    ips.as_ref()?
        .iter()
        .find(|ip| ip.contains('.') && !ip.contains(':'))
        .cloned()
}

/// Builds an ephemeral WireGuard-NT (`10.77.0.0/16`) tunnel configuration pointing to
/// the user's MagnoHost relay server, matching XOrA Play's virtual LAN subnet design.
pub fn build_wireguard_nt_config(
    room_code: &str,
    is_host: bool,
    peer_slot: u8,
    local_private_key: &str,
    relay_public_key: &str,
    relay_endpoint: &str,
) -> WireGuardTunnelSpec {
    let hash = crc32fast::hash(room_code.trim().to_uppercase().as_bytes());
    let room_octet = ((hash % 250) + 1) as u8;
    let host_octet = if is_host {
        1u8
    } else {
        (peer_slot.clamp(1, 200)) + 1
    };
    let local_ip = format!("10.77.{room_octet}.{host_octet}");
    let listen_port = 51820 + ((hash % 1000) as u16);
    let endpoint = if relay_endpoint.trim().is_empty() {
        "relay.friendo.app:51820".to_string()
    } else {
        relay_endpoint.trim().to_string()
    };

    let config_text = format!(
        "[Interface]\n\
PrivateKey = {priv_key}\n\
Address = {local_ip}/16\n\
ListenPort = {listen_port}\n\
MTU = 1380\n\
\n\
[Peer]\n\
# Friendo Play MagnoHost Relay ({room})\n\
PublicKey = {pub_key}\n\
Endpoint = {endpoint}\n\
AllowedIPs = 10.77.0.0/16\n\
PersistentKeepalive = 25\n",
        priv_key = if local_private_key.trim().is_empty() {
            "<GENERATE_WIREGUARD_PRIVATE_KEY>"
        } else {
            local_private_key.trim()
        },
        pub_key = if relay_public_key.trim().is_empty() {
            "<MAGNOHOST_RELAY_PUBLIC_KEY>"
        } else {
            relay_public_key.trim()
        },
        room = room_code.trim().to_uppercase(),
    );

    WireGuardTunnelSpec {
        room_code: room_code.trim().to_uppercase(),
        local_ip,
        subnet: "10.77.0.0/16".into(),
        listen_port,
        relay_endpoint: endpoint,
        config_text,
    }
}

/// Validates emulator ID, emulator version, and ROM hash match before joining a room.
pub fn validate_room_compatibility(
    room: &NetplayRoom,
    local_emulator_id: &str,
    local_emulator_version: &str,
    local_rom_hash: Option<&str>,
) -> CompatibilityReport {
    let mut warnings = Vec::new();
    let emu_same = room
        .emulator_id
        .trim()
        .eq_ignore_ascii_case(local_emulator_id.trim());
    if !emu_same {
        warnings.push(format!(
            "Emulador diferente: sala usa '{}', local usa '{}'.",
            room.emulator_id, local_emulator_id
        ));
    }

    let version_same = room.emulator_version.trim().is_empty()
        || local_emulator_version.trim().is_empty()
        || room
            .emulator_version
            .trim()
            .eq_ignore_ascii_case(local_emulator_version.trim());
    if !version_same {
        warnings.push(format!(
            "Versão de emulador divergente: sala '{}', local '{}' (pode causar dessincronização).",
            room.emulator_version, local_emulator_version
        ));
    }

    let hash_match = match (
        room.rom_hash.as_deref().filter(|s| !s.trim().is_empty()),
        local_rom_hash.filter(|s| !s.trim().is_empty()),
    ) {
        (Some(a), Some(b)) => {
            if a.trim().eq_ignore_ascii_case(b.trim()) {
                "matched".to_string()
            } else {
                warnings.push(
                    "Hash da ROM diferente entre host e cliente — risco alto de desync!".into(),
                );
                "mismatch".to_string()
            }
        }
        _ => "unknown".to_string(),
    };

    let compatible = emu_same && hash_match != "mismatch";

    CompatibilityReport {
        compatible,
        hash_match,
        emulator_match: emu_same && version_same,
        warnings,
    }
}

/// Pure function that patches `ppsspp.ini` content cleanly:
/// ensures `[Network]` section has `EnableNetworking = True`, `proAdhocServer = <host_ip>`,
/// `PortOffset = <port_offset>`, and `EnableAdhocServer = True/False`, while preserving all
/// existing sections, keys, and comments verbatim.
pub fn patch_ppsspp_ini_content(
    ini_content: &str,
    host_ip: &str,
    port_offset: u16,
    enable_adhoc_server: bool,
) -> String {
    let adhoc_val = if enable_adhoc_server { "True" } else { "False" };
    let port_val = port_offset.to_string();

    let desired: [(&str, &str); 4] = [
        ("EnableNetworking", "True"),
        ("proAdhocServer", host_ip.trim()),
        ("PortOffset", &port_val),
        ("EnableAdhocServer", adhoc_val),
    ];

    let mut out_lines: Vec<String> = Vec::new();
    let mut in_network = false;
    let mut found_network = false;
    let mut written = [false; 4];

    for raw_line in ini_content.lines() {
        let trimmed = raw_line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if in_network {
                // Flush any missing [Network] keys before leaving the section
                for (idx, (k, v)) in desired.iter().enumerate() {
                    if !written[idx] {
                        out_lines.push(format!("{k} = {v}"));
                        written[idx] = true;
                    }
                }
            }
            in_network = trimmed.eq_ignore_ascii_case("[Network]");
            if in_network {
                found_network = true;
            }
            out_lines.push(raw_line.to_string());
            continue;
        }

        if in_network && !trimmed.starts_with('#') && !trimmed.starts_with(';') {
            if let Some((key_part, _)) = trimmed.split_once('=') {
                let k_clean = key_part.trim();
                let mut replaced = false;
                for (idx, (dk, dv)) in desired.iter().enumerate() {
                    if k_clean.eq_ignore_ascii_case(dk) {
                        out_lines.push(format!("{dk} = {dv}"));
                        written[idx] = true;
                        replaced = true;
                        break;
                    }
                }
                if replaced {
                    continue;
                }
            }
        }

        out_lines.push(raw_line.to_string());
    }

    if in_network {
        for (idx, (k, v)) in desired.iter().enumerate() {
            if !written[idx] {
                out_lines.push(format!("{k} = {v}"));
            }
        }
    } else if !found_network {
        if !out_lines.is_empty() && !out_lines.last().map(|l| l.is_empty()).unwrap_or(true) {
            out_lines.push(String::new());
        }
        out_lines.push("[Network]".to_string());
        for (k, v) in desired {
            out_lines.push(format!("{k} = {v}"));
        }
    }

    let mut result = out_lines.join("\n");
    if !result.ends_with('\n') {
        result.push('\n');
    }
    result
}

/// Locates `ppsspp.ini` across standard Windows & EmuDeck directories.
pub fn find_ppsspp_ini() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(docs) = dirs::document_dir() {
        candidates.push(docs.join("PPSSPP").join("PSP").join("SYSTEM").join("ppsspp.ini"));
    }
    if let Some(roaming) = dirs::config_dir() {
        candidates.push(roaming.join("PPSSPP").join("PSP").join("SYSTEM").join("ppsspp.ini"));
    }
    candidates.push(PathBuf::from(r"C:\Emulation\tools\ppsspp\memstick\PSP\SYSTEM\ppsspp.ini"));

    candidates.into_iter().find(|p| p.is_file())
}

/// Backs up (once) and patches `ppsspp.ini` on disk for instant Friendo Play PSP ad-hoc sessions.
pub fn patch_ppsspp_ini_file(
    ini_path: &Path,
    host_ip: &str,
    port_offset: u16,
    enable_adhoc_server: bool,
) -> Result<PathBuf> {
    let original = if ini_path.exists() {
        std::fs::read_to_string(ini_path)
            .with_context(|| format!("não foi possível ler {}", ini_path.display()))?
    } else {
        if let Some(parent) = ini_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        String::new()
    };

    let backup_path = ini_path.with_extension("ini.friendo.bak");
    if ini_path.exists() && !backup_path.exists() {
        let _ = std::fs::write(&backup_path, &original);
    }

    let patched = patch_ppsspp_ini_content(&original, host_ip, port_offset, enable_adhoc_server);
    std::fs::write(ini_path, patched)
        .with_context(|| format!("falha ao gravar {}", ini_path.display()))?;
    Ok(ini_path.to_path_buf())
}

/// Builds emulator-specific Netplay launch arguments for RetroArch (`-H`/`-C`),
/// PPSSPP (with auto-patched `ppsspp.ini`), Dolphin, Azahar/Citra, and Ryujinx LDN.
pub fn build_netplay_launch_args(
    emulator_id: &str,
    rom_path: &str,
    is_host: bool,
    host_ip: &str,
    port: u16,
    room_code: &str,
    retroarch_core: Option<&str>,
    ppsspp_ini_override: Option<&Path>,
) -> EmulatorNetplayLaunch {
    let emu = emulator_id.trim().to_lowercase();
    let port_str = port.to_string();

    match emu.as_str() {
        "retroarch" => {
            let mut args = Vec::new();
            if let Some(core) = retroarch_core.filter(|c| !c.trim().is_empty()) {
                args.push("-L".into());
                args.push(core.to_string());
            }
            if is_host {
                args.push("-H".into());
            } else {
                args.push("-C".into());
                args.push(host_ip.to_string());
            }
            args.push("--port".into());
            args.push(port_str);
            args.push("-f".into());
            args.push(rom_path.to_string());
            EmulatorNetplayLaunch {
                emulator_id: "retroarch".into(),
                args,
                notes: if is_host {
                    format!("RetroArch hospedando Netplay na porta {port} (IP {host_ip}).")
                } else {
                    format!("RetroArch conectando ao host {host_ip}:{port}.")
                },
                patched_config_path: None,
            }
        }
        "ppsspp" => {
            let port_offset = if port >= 1000 { port } else { 10_000 };
            let ini_target = ppsspp_ini_override
                .map(|p| p.to_path_buf())
                .or_else(find_ppsspp_ini);
            let patched = ini_target
                .as_deref()
                .and_then(|p| patch_ppsspp_ini_file(p, host_ip, port_offset, is_host).ok())
                .map(|p| p.to_string_lossy().to_string());

            EmulatorNetplayLaunch {
                emulator_id: "ppsspp".into(),
                args: vec!["--fullscreen".into(), rom_path.to_string()],
                notes: format!(
                    "PPSSPP configurado via ppsspp.ini (proAdhocServer={host_ip}, PortOffset={port_offset}, EnableAdhocServer={is_host})."
                ),
                patched_config_path: patched,
            }
        }
        "dolphin" => {
            let mut args = vec![
                "-b".into(),
                "-e".into(),
                rom_path.to_string(),
                "-C".into(),
                "Dolphin.Display.Fullscreen=True".into(),
                "-C".into(),
                "Dolphin.NetPlay.TraversalChoice=direct".into(),
                "-C".into(),
                format!("Dolphin.NetPlay.Address={host_ip}"),
            ];
            if is_host {
                args.push("-C".into());
                args.push(format!("Dolphin.NetPlay.HostPort={port}"));
            } else {
                args.push("-C".into());
                args.push(format!("Dolphin.NetPlay.ConnectPort={port}"));
            }
            EmulatorNetplayLaunch {
                emulator_id: "dolphin".into(),
                args,
                notes: format!("Dolphin Netplay direto em {host_ip}:{port} (sala {room_code})."),
                patched_config_path: None,
            }
        }
        "azahar" | "citra" => EmulatorNetplayLaunch {
            emulator_id: emu,
            args: vec!["-f".into(), rom_path.to_string()],
            notes: format!(
                "Azahar/Citra Multiplayer: conecte na sala direta {host_ip}:{port} (código {room_code})."
            ),
            patched_config_path: None,
        },
        "ryujinx" => {
            let ldn_passphrase = format!("FRIENDO-{}", room_code.replace('-', ""));
            EmulatorNetplayLaunch {
                emulator_id: "ryujinx".into(),
                args: vec!["--fullscreen".into(), rom_path.to_string()],
                notes: format!(
                    "Ryujinx LDN: ative 'Local Wireless (LDN)' com passphrase '{ldn_passphrase}' na interface virtual {host_ip}."
                ),
                patched_config_path: None,
            }
        }
        other => EmulatorNetplayLaunch {
            emulator_id: other.to_string(),
            args: vec![rom_path.to_string()],
            notes: format!("Iniciando {other} na sala {room_code} ({host_ip}:{port})."),
            patched_config_path: None,
        },
    }
}

/// Opens a room on this PC. The address friends connect to is the Tailscale IP:
/// without Tailscale connected there is no way for them to reach this PC, so the
/// room is refused instead of showing a made-up address.
pub async fn create_room(
    host_name: &str,
    game_id: &str,
    game_title: &str,
    emulator_id: &str,
    rom_hash: Option<String>,
) -> Result<NetplayRoom> {
    let ts = detect_tailscale_status().await;
    let ip = match (ts.running, ts.self_ip) {
        (true, Some(ip)) => ip,
        (false, _) if ts.installed => bail!("{}", crate::i18n::msg("err.netplay.tailscale_disconnected")),
        _ => bail!("{}", crate::i18n::msg("err.netplay.tailscale_required")),
    };
    let port = default_port_for_emulator(emulator_id);
    Ok(NetplayRoom {
        room_code: generate_room_code(),
        host_name: host_name.to_string(),
        game_id: game_id.to_string(),
        game_title: game_title.to_string(),
        emulator_id: emulator_id.to_string(),
        emulator_version: "auto".into(),
        rom_hash,
        transport: "tailscale".into(),
        host_virtual_ip: ip.clone(),
        port,
        peers: vec![NetplayPeer {
            name: host_name.to_string(),
            virtual_ip: ip,
            hash_match: "same_build".into(),
            ping_ms: None,
        }],
        status: "hosting".into(),
        created_at: chrono::Utc::now().timestamp_millis(),
    })
}

/// Invite code as sent in the chat: `ABCD-1234@100.64.0.7:55435`.
pub fn invite_code(room: &NetplayRoom) -> String {
    format!("{}@{}:{}", room.room_code, room.host_virtual_ip, room.port)
}

/// Reads an invite code back: room code plus the host address, when present.
pub fn parse_invite_code(raw: &str) -> Result<(String, Option<(String, u16)>)> {
    let (code, host) = match raw.trim().split_once('@') {
        Some((c, h)) => (c, Some(h.trim())),
        None => (raw.trim(), None),
    };
    let code = normalize_room_code(code)?;
    let host = match host {
        Some(h) => {
            let (ip, port) = h
                .rsplit_once(':')
                .context(crate::i18n::msg("err.netplay.invalid_invite"))?;
            let port: u16 = port
                .parse()
                .context(crate::i18n::msg("err.netplay.invalid_invite"))?;
            if ip.parse::<std::net::IpAddr>().is_err() {
                bail!("{}", crate::i18n::msg("err.netplay.invalid_invite"));
            }
            Some((ip.to_string(), port))
        }
        None => None,
    };
    Ok((code, host))
}

fn default_port_for_emulator(emulator_id: &str) -> u16 {
    match emulator_id.trim().to_lowercase().as_str() {
        "retroarch" => 55435,
        "ppsspp" => 10000,
        "dolphin" => 2626,
        "azahar" | "citra" => 24872,
        "ryujinx" => 30456,
        _ => 55435,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invite_code_carries_the_host_address() {
        let (code, host) = parse_invite_code("abcd1234@100.64.0.7:55435").unwrap();
        assert_eq!(code, "ABCD-1234");
        assert_eq!(host, Some(("100.64.0.7".to_string(), 55435)));
        assert_eq!(parse_invite_code("ABCD-1234").unwrap().1, None);
        assert!(parse_invite_code("ABCD-1234@nada:1").is_err());
        assert!(parse_invite_code("ABCD-1234@100.64.0.7:porta").is_err());
    }

    #[test]
    fn room_code_format_and_normalization() {
        let code = generate_room_code();
        assert_eq!(code.len(), 9);
        assert_eq!(&code[4..5], "-");
        assert_eq!(normalize_room_code(" abcd1234 ").unwrap(), "ABCD-1234");
        assert!(normalize_room_code("SHORT").is_err());
    }

    #[test]
    fn ppsspp_ini_patcher_updates_network_section_and_preserves_other_sections() {
        let existing = r#"; PPSSPP config
[General]
FirstRun = False
Language = pt_BR

[Network]
EnableNetworking = False
proAdhocServer = coldbird.net
PortOffset = 0
EnableWlan = True

[Graphics]
GraphicsBackend = 3 (VULKAN)
"#;
        let patched = patch_ppsspp_ini_content(existing, "100.64.0.12", 10000, true);
        assert!(patched.contains("[General]\nFirstRun = False"));
        assert!(patched.contains("EnableNetworking = True"));
        assert!(patched.contains("proAdhocServer = 100.64.0.12"));
        assert!(patched.contains("PortOffset = 10000"));
        assert!(patched.contains("EnableAdhocServer = True"));
        assert!(patched.contains("EnableWlan = True"));
        assert!(patched.contains("[Graphics]\nGraphicsBackend = 3 (VULKAN)"));

        // Also test when [Network] section is completely absent
        let minimal = "[General]\nFirstRun = False\n";
        let patched2 = patch_ppsspp_ini_content(minimal, "10.77.42.1", 10000, false);
        assert!(patched2.contains("[Network]"));
        assert!(patched2.contains("proAdhocServer = 10.77.42.1"));
        assert!(patched2.contains("EnableAdhocServer = False"));
    }

    #[test]
    fn wireguard_nt_config_uses_10_77_subnet_and_compat_validator_checks_hashes() {
        let wg_host = build_wireguard_nt_config("ABCD-1234", true, 0, "privA", "pubRelay", "magno.friendo.app:51820");
        let wg_peer = build_wireguard_nt_config("ABCD-1234", false, 1, "privB", "pubRelay", "magno.friendo.app:51820");
        assert!(wg_host.local_ip.starts_with("10.77."));
        assert!(wg_host.local_ip.ends_with(".1"));
        assert!(wg_peer.local_ip.ends_with(".2"));
        assert!(wg_host.config_text.contains("AllowedIPs = 10.77.0.0/16"));

        let room = NetplayRoom {
            room_code: "ABCD-1234".into(),
            host_name: "Player".into(),
            game_id: "psp:mhfu".into(),
            game_title: "Monster Hunter".into(),
            emulator_id: "ppsspp".into(),
            emulator_version: "1.18.1".into(),
            rom_hash: Some("deadbeef".into()),
            transport: "tailscale".into(),
            host_virtual_ip: "100.64.1.2".into(),
            port: 10000,
            peers: vec![],
            status: "waiting".into(),
            created_at: 0,
        };
        let ok_rep = validate_room_compatibility(&room, "ppsspp", "1.18.1", Some("DEADBEEF"));
        assert!(ok_rep.compatible);
        assert_eq!(ok_rep.hash_match, "matched");

        let bad_rep = validate_room_compatibility(&room, "ppsspp", "1.18.1", Some("cafebabe"));
        assert!(!bad_rep.compatible);
        assert_eq!(bad_rep.hash_match, "mismatch");
    }

    #[test]
    fn tailscale_status_json_parser_extracts_ipv4_and_online_peers() {
        let raw = r#"{
            "BackendState": "Running",
            "Self": {"HostName": "player-pc", "TailscaleIPs": ["100.88.10.5", "fd7a::1"], "Online": true},
            "Peer": {
                "p1": {"HostName": "sora-deck", "TailscaleIPs": ["100.88.10.9"], "Online": true},
                "p2": {"HostName": "offline-box", "TailscaleIPs": ["100.88.10.20"], "Online": false}
            }
        }"#;
        let ts = parse_tailscale_status_json(raw);
        assert!(ts.running);
        assert_eq!(ts.self_ip.as_deref(), Some("100.88.10.5"));
        assert_eq!(ts.peers.len(), 1);
        assert_eq!(ts.peers[0].name, "sora-deck");
    }

    #[test]
    fn emulator_netplay_launch_args_for_all_supported_emulators() {
        let ra = build_netplay_launch_args("retroarch", "game.sfc", true, "100.1.2.3", 55435, "ABCD-1234", Some("snes9x_libretro.dll"), None);
        assert!(ra.args.contains(&"-H".to_string()));
        assert!(ra.args.contains(&"snes9x_libretro.dll".to_string()));

        let ra_c = build_netplay_launch_args("retroarch", "game.sfc", false, "100.1.2.3", 55435, "ABCD-1234", None, None);
        assert!(ra_c.args.contains(&"-C".to_string()));
        assert!(ra_c.args.contains(&"100.1.2.3".to_string()));

        let dol = build_netplay_launch_args("dolphin", "melee.iso", false, "100.1.2.3", 2626, "ABCD-1234", None, None);
        assert!(dol.args.iter().any(|a| a.contains("Dolphin.NetPlay.Address=100.1.2.3")));

        let ryu = build_netplay_launch_args("ryujinx", "mk8.nsp", true, "100.1.2.3", 30456, "ABCD-1234", None, None);
        assert!(ryu.notes.contains("FRIENDO-ABCD1234"));
    }
}
