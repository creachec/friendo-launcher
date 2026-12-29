//! Streaming file hashing for GitHub release SHA-256 verification and user-supplied ROM hash
//! checking (`sha1`, `sha256`, `md5`, `crc32`). Pure Rust with zero extra crate dependencies.

use anyhow::{Context, Result};
use md5::Md5;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::Read;
use std::path::Path;

const BUF_SIZE: usize = 256 * 1024;

/// Pure-Rust RFC 3174 / FIPS 180-4 SHA-1 implementation for ROM hash verification.
#[derive(Clone)]
pub struct Sha1 {
    state: [u32; 5],
    block: [u8; 64],
    block_len: usize,
    total_bytes: u64,
}

impl Default for Sha1 {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha1 {
    pub fn new() -> Self {
        Self {
            state: [
                0x6745_2301,
                0xEFCD_AB89,
                0x98BA_DCFE,
                0x1032_5476,
                0xC3D2_E1F0,
            ],
            block: [0u8; 64],
            block_len: 0,
            total_bytes: 0,
        }
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.total_bytes = self.total_bytes.wrapping_add(data.len() as u64);
        if self.block_len > 0 {
            let need = 64 - self.block_len;
            let take = need.min(data.len());
            self.block[self.block_len..self.block_len + take].copy_from_slice(&data[..take]);
            self.block_len += take;
            data = &data[take..];
            if self.block_len == 64 {
                let blk = self.block;
                self.compress(&blk);
                self.block_len = 0;
            }
        }
        while data.len() >= 64 {
            let mut blk = [0u8; 64];
            blk.copy_from_slice(&data[..64]);
            self.compress(&blk);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.block[..data.len()].copy_from_slice(data);
            self.block_len = data.len();
        }
    }

    pub fn finalize_hex(mut self) -> String {
        let bit_len = self.total_bytes.wrapping_mul(8);
        self.update(&[0x80]);
        if self.block_len > 56 {
            let pad = [0u8; 64];
            self.update(&pad[..(64 - self.block_len)]);
        }
        let zeros = 56 - self.block_len;
        if zeros > 0 {
            let pad = [0u8; 56];
            self.update(&pad[..zeros]);
        }
        self.update(&bit_len.to_be_bytes());
        format!(
            "{:08x}{:08x}{:08x}{:08x}{:08x}",
            self.state[0], self.state[1], self.state[2], self.state[3], self.state[4]
        )
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            let o = i * 4;
            w[i] = u32::from_be_bytes([block[o], block[o + 1], block[o + 2], block[o + 3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }

        let [mut a, mut b, mut c, mut d, mut e] = self.state;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }

        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
    }
}

/// Computes lowercase hex SHA-256 of a file by streaming in 256 KiB chunks.
pub fn sha256_file(path: &Path) -> Result<String> {
    let mut file = File::open(path).context(crate::i18n::msg("err.open.not_found"))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; BUF_SIZE];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

#[derive(Debug, Clone, Default)]
pub struct ComputedHashes {
    pub sha1: Option<String>,
    pub sha256: Option<String>,
    pub md5: Option<String>,
    pub crc32: Option<String>,
}

impl ComputedHashes {
    pub fn get(&self, algo: &str) -> Option<&str> {
        match algo.trim().to_ascii_lowercase().as_str() {
            "sha1" | "sha-1" => self.sha1.as_deref(),
            "sha256" | "sha-256" => self.sha256.as_deref(),
            "md5" => self.md5.as_deref(),
            "crc32" | "crc-32" => self.crc32.as_deref(),
            _ => None,
        }
    }
}

/// Computes only the requested algorithms in a single streaming pass over `path`.
pub fn hash_file_algos(path: &Path, algos: &[&str]) -> Result<ComputedHashes> {
    let need_sha1 = algos.iter().any(|a| matches!(a.to_ascii_lowercase().as_str(), "sha1" | "sha-1"));
    let need_sha256 = algos.iter().any(|a| matches!(a.to_ascii_lowercase().as_str(), "sha256" | "sha-256"));
    let need_md5 = algos.iter().any(|a| a.eq_ignore_ascii_case("md5"));
    let need_crc32 = algos.iter().any(|a| matches!(a.to_ascii_lowercase().as_str(), "crc32" | "crc-32"));

    if !need_sha1 && !need_sha256 && !need_md5 && !need_crc32 {
        return Ok(ComputedHashes::default());
    }

    let mut file = File::open(path).context(crate::i18n::msg("err.recomp.rom_not_found"))?;
    let mut h_sha1 = need_sha1.then(Sha1::new);
    let mut h_sha256 = need_sha256.then(Sha256::new);
    let mut h_md5 = need_md5.then(Md5::new);
    let mut h_crc32 = need_crc32.then(crc32fast::Hasher::new);

    let mut buf = vec![0u8; BUF_SIZE];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        let chunk = &buf[..n];
        if let Some(h) = h_sha1.as_mut() {
            h.update(chunk);
        }
        if let Some(h) = h_sha256.as_mut() {
            h.update(chunk);
        }
        if let Some(h) = h_md5.as_mut() {
            h.update(chunk);
        }
        if let Some(h) = h_crc32.as_mut() {
            h.update(chunk);
        }
    }

    Ok(ComputedHashes {
        sha1: h_sha1.map(|h| h.finalize_hex()),
        sha256: h_sha256.map(|h| format!("{:x}", h.finalize())),
        md5: h_md5.map(|h| format!("{:x}", h.finalize())),
        crc32: h_crc32.map(|h| format!("{:08x}", h.finalize())),
    })
}

/// Parses a GitHub Releases API asset `digest` string (`"sha256:<64 hex>"`).
pub fn parse_github_sha256_digest(raw: Option<&str>) -> Option<String> {
    let s = raw?.trim();
    let hex = s
        .strip_prefix("sha256:")
        .or_else(|| s.strip_prefix("SHA256:"))?;
    let hex = hex.trim();
    if hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(hex.to_ascii_lowercase())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn sha1_matches_fips_180_4_test_vectors() {
        let mut h = Sha1::new();
        h.update(b"");
        assert_eq!(h.finalize_hex(), "da39a3ee5e6b4b0d3255bfef95601890afd80709");

        let mut h = Sha1::new();
        h.update(b"abc");
        assert_eq!(h.finalize_hex(), "a9993e364706816aba3e25717850c26c9cd0d89d");

        let mut h = Sha1::new();
        h.update(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq");
        assert_eq!(h.finalize_hex(), "84983e441c3bd26ebaae4aa1f95129e5e54670f1");
    }

    #[test]
    fn streams_all_four_hash_algorithms_in_one_pass() {
        let p = std::env::temp_dir().join(format!("friendo-hash-{}.bin", uuid::Uuid::new_v4()));
        let mut f = File::create(&p).unwrap();
        f.write_all(b"abc").unwrap();
        drop(f);

        let got = hash_file_algos(&p, &["sha1", "sha256", "md5", "crc32"]).unwrap();
        assert_eq!(got.sha1.as_deref(), Some("a9993e364706816aba3e25717850c26c9cd0d89d"));
        assert_eq!(
            got.sha256.as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
        assert_eq!(got.md5.as_deref(), Some("900150983cd24fb0d6963f7d28e17f72"));
        assert_eq!(got.crc32.as_deref(), Some("352441c2"));
        assert_eq!(
            sha256_file(&p).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn parses_github_sha256_digest_strictly() {
        let valid = "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(
            parse_github_sha256_digest(Some(valid)).as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
        assert_eq!(parse_github_sha256_digest(Some("md5:1234")), None);
        assert_eq!(parse_github_sha256_digest(Some("sha256:short")), None);
        assert_eq!(parse_github_sha256_digest(None), None);
    }
}
