use anyhow::{anyhow, Result};
use md5::{Digest, Md5};
use std::fs::File;
use std::io::Read;
use std::path::Path;

const MAX_READ_BYTES: usize = 64 * 1024 * 1024; // 64 MiB safe ceiling for huge ISOs/NSPs

/// Computes a RetroAchievements-compatible ROM hash from a file on disk (transparently
/// unpacking `.zip` archives and applying console-specific header/endian rules).
pub fn hash_rom_for_platform(path: &Path, platform_id: &str) -> Result<String> {
    if !path.is_file() {
        return Err(anyhow!("Arquivo ROM não encontrado: {}", path.display()));
    }

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    if ext == "zip" {
        let file = File::open(path)?;
        let mut archive = zip::ZipArchive::new(file)?;
        let mut best_idx: Option<(usize, u64)> = None;
        for i in 0..archive.len() {
            if let Ok(entry) = archive.by_index(i) {
                if entry.is_dir() {
                    continue;
                }
                let name = entry.name().to_lowercase();
                if name.ends_with(".txt")
                    || name.ends_with(".nfo")
                    || name.ends_with(".md")
                    || name.ends_with(".diz")
                    || name.ends_with(".png")
                    || name.ends_with(".jpg")
                {
                    continue;
                }
                let sz = entry.size();
                if best_idx.map(|(_, b)| sz > b).unwrap_or(true) {
                    best_idx = Some((i, sz));
                }
            }
        }
        if let Some((idx, _)) = best_idx {
            let mut entry = archive.by_index(idx)?;
            let mut buf = Vec::new();
            entry
                .by_ref()
                .take(MAX_READ_BYTES as u64)
                .read_to_end(&mut buf)?;
            return Ok(hash_rom_bytes(&buf, platform_id));
        }
        return Err(anyhow!("Arquivo ZIP não contém ROM válida: {}", path.display()));
    }

    let mut file = File::open(path)?;
    let mut buf = Vec::new();
    file.by_ref()
        .take(MAX_READ_BYTES as u64)
        .read_to_end(&mut buf)?;
    Ok(hash_rom_bytes(&buf, platform_id))
}

/// Pure RetroAchievements ROM hashing engine matching `rcheevos` algorithms per platform.
pub fn hash_rom_bytes(data: &[u8], platform_id: &str) -> String {
    match platform_id.to_lowercase().as_str() {
        "nes" => hash_nes(data),
        "snes" => hash_snes(data),
        "n64" => hash_n64(data),
        "genesis" | "megadrive" | "md" => hash_genesis(data),
        "pce" | "pcengine" => hash_strip_512_if_present(data),
        "nds" | "ds" => hash_nds(data),
        // GB, GBC, GBA, Master System, Game Gear, Atari 2600, generic fallback: raw MD5
        _ => md5_hex(data),
    }
}

/// Computes both CRC32 (8-char lowercase hex) and MD5 (32-char lowercase hex) for netplay/verification.
pub fn compute_crc32_and_md5(data: &[u8]) -> (String, String) {
    let crc = crc32fast::hash(data);
    (format!("{crc:08x}"), md5_hex(data))
}

/// NES (`rcheevos` rc_hash_nes): strips the 16-byte iNES / NES 2.0 header (`"NES\x1a"`).
fn hash_nes(data: &[u8]) -> String {
    if data.len() > 16 && &data[0..4] == b"NES\x1a" {
        md5_hex(&data[16..])
    } else {
        md5_hex(data)
    }
}

/// SNES (`rcheevos` rc_hash_snes): strips 512-byte SMC/SWC copier header when `len % 1024 == 512`.
fn hash_snes(data: &[u8]) -> String {
    hash_strip_512_if_present(data)
}

fn hash_strip_512_if_present(data: &[u8]) -> String {
    if data.len() > 512 && data.len() % 1024 == 512 {
        md5_hex(&data[512..])
    } else {
        md5_hex(data)
    }
}

/// N64 (`rcheevos` rc_hash_n64): normalizes `.v64` (byte-swapped) and `.n64` (little-endian)
/// to big-endian `.z64` (`80 37 12 40`) before MD5 hashing.
fn hash_n64(data: &[u8]) -> String {
    if data.len() < 4 {
        return md5_hex(data);
    }
    let sig = [data[0], data[1], data[2], data[3]];
    match sig {
        // .z64 big-endian native
        [0x80, 0x37, 0x12, 0x40] => md5_hex(data),
        // .v64 byte-swapped (pairs of 2 bytes)
        [0x37, 0x80, 0x40, 0x12] => {
            let mut normalized = data.to_vec();
            for chunk in normalized.chunks_exact_mut(2) {
                chunk.swap(0, 1);
            }
            md5_hex(&normalized)
        }
        // .n64 word-swapped little-endian (4-byte words)
        [0x40, 0x12, 0x37, 0x80] => {
            let mut normalized = data.to_vec();
            for chunk in normalized.chunks_exact_mut(4) {
                chunk.reverse();
            }
            md5_hex(&normalized)
        }
        _ => md5_hex(data),
    }
}

/// Genesis / Mega Drive: detects Super Magic Drive (`.smd`) 512-byte header + 16KB interleaved blocks
/// and de-interleaves them into standard binary layout before MD5 hashing.
fn hash_genesis(data: &[u8]) -> String {
    if data.len() >= 512 + 16_384
        && (data.len() - 512) % 16_384 == 0
        && data[8] == 0xAA
        && data[9] == 0xBB
    {
        let payload = &data[512..];
        let mut out = vec![0u8; payload.len()];
        for (block_idx, block) in payload.chunks_exact(16_384).enumerate() {
            let dst = &mut out[block_idx * 16_384..(block_idx + 1) * 16_384];
            for i in 0..8_192 {
                dst[i * 2] = block[8_192 + i];
                dst[i * 2 + 1] = block[i];
            }
        }
        return md5_hex(&out);
    }
    md5_hex(data)
}

/// Nintendo DS (`rcheevos` rc_hash_nds): hashes 0x160 header + ARM9 + ARM7 + Icon/Title banner.
fn hash_nds(data: &[u8]) -> String {
    if data.len() < 0x160 {
        return md5_hex(data);
    }
    let read_u32 = |off: usize| -> usize {
        u32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]]) as usize
    };
    let arm9_off = read_u32(0x20);
    let arm9_size = read_u32(0x2C);
    let arm7_off = read_u32(0x30);
    let arm7_size = read_u32(0x3C);
    let icon_off = read_u32(0x68);

    let arm9_end = arm9_off.saturating_add(arm9_size);
    let arm7_end = arm7_off.saturating_add(arm7_size);
    let icon_end = icon_off.saturating_add(0x840);

    if arm9_size > 0
        && arm7_size > 0
        && arm9_end <= data.len()
        && arm7_end <= data.len()
        && icon_off > 0
        && icon_end <= data.len()
    {
        let mut hasher = Md5::new();
        hasher.update(&data[0..0x160]);
        hasher.update(&data[arm9_off..arm9_end]);
        hasher.update(&data[arm7_off..arm7_end]);
        hasher.update(&data[icon_off..icon_end]);
        return format!("{:x}", hasher.finalize());
    }

    md5_hex(data)
}

fn md5_hex(bytes: &[u8]) -> String {
    let mut hasher = Md5::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn nes_strips_16_byte_ines_header() {
        let payload = vec![0xA9u8, 0x00, 0x8D, 0x00, 0x20, 0x60];
        let mut with_header = Vec::with_capacity(16 + payload.len());
        with_header.extend_from_slice(b"NES\x1a\x02\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00");
        with_header.extend_from_slice(&payload);

        let h_raw = hash_rom_bytes(&payload, "nes");
        let h_ines = hash_rom_bytes(&with_header, "nes");
        assert_eq!(h_raw, h_ines);
        assert_eq!(h_ines.len(), 32);
    }

    #[test]
    fn snes_strips_512_byte_smc_header() {
        let rom = vec![0xEAu8; 4096];
        let mut smc = vec![0x00u8; 512];
        smc.extend_from_slice(&rom);

        assert_eq!(hash_rom_bytes(&rom, "snes"), hash_rom_bytes(&smc, "snes"));
    }

    #[test]
    fn n64_normalizes_z64_v64_and_n64_to_same_hash() {
        let z64 = vec![0x80, 0x37, 0x12, 0x40, 0x11, 0x22, 0x33, 0x44];
        let v64 = vec![0x37, 0x80, 0x40, 0x12, 0x22, 0x11, 0x44, 0x33];
        let n64 = vec![0x40, 0x12, 0x37, 0x80, 0x44, 0x33, 0x22, 0x11];

        let hz = hash_rom_bytes(&z64, "n64");
        let hv = hash_rom_bytes(&v64, "n64");
        let hn = hash_rom_bytes(&n64, "n64");
        assert_eq!(hz, hv);
        assert_eq!(hz, hn);
    }

    #[test]
    fn zip_extraction_matches_direct_rom_hash() {
        let tmp = std::env::temp_dir().join(format!("friendo_ra_zip_{}.zip", uuid::Uuid::new_v4()));
        let rom_bytes = vec![0x55u8; 2048];
        let mut smc = vec![0x01u8; 512];
        smc.extend_from_slice(&rom_bytes);

        {
            let f = File::create(&tmp).unwrap();
            let mut z = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            z.start_file("readme.txt", opts).unwrap();
            z.write_all(b"info").unwrap();
            z.start_file("SuperTest.smc", opts).unwrap();
            z.write_all(&smc).unwrap();
            z.finish().unwrap();
        }

        let zipped_hash = hash_rom_for_platform(&tmp, "snes").unwrap();
        let direct_hash = hash_rom_bytes(&rom_bytes, "snes");
        assert_eq!(zipped_hash, direct_hash);
        let _ = std::fs::remove_file(&tmp);
    }
}
