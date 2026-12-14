use anyhow::{Context, Result};
use base64::Engine;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

pub struct SecretVault {
    path: PathBuf,
}

impl SecretVault {
    pub fn new(app_data_dir: PathBuf) -> Self {
        let _ = fs::create_dir_all(&app_data_dir);
        Self {
            path: app_data_dir.join("secrets.dpapi.json"),
        }
    }

    pub fn set_secret(&self, key: &str, plaintext: &str) -> Result<()> {
        let mut map = self.load_map()?;
        if plaintext.is_empty() {
            map.remove(key);
        } else {
            let enc = dpapi_protect(plaintext.as_bytes())?;
            map.insert(
                key.to_string(),
                base64::engine::general_purpose::STANDARD.encode(enc),
            );
        }
        let body = serde_json::to_string_pretty(&map)?;
        fs::write(&self.path, body).context("failed writing encrypted vault")?;
        Ok(())
    }

    pub fn get_secret(&self, key: &str) -> Result<Option<String>> {
        let map = self.load_map()?;
        let Some(b64) = map.get(key) else {
            return Ok(None);
        };
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .context("invalid base64 in vault")?;
        let plain = dpapi_unprotect(&bytes)?;
        Ok(Some(String::from_utf8(plain)?))
    }

    pub fn has_secret(&self, key: &str) -> bool {
        self.load_map()
            .map(|m| m.contains_key(key))
            .unwrap_or(false)
    }

    pub fn list_keys(&self) -> Vec<String> {
        self.load_map()
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default()
    }

    fn load_map(&self) -> Result<HashMap<String, String>> {
        if !self.path.exists() {
            return Ok(HashMap::new());
        }
        let raw = fs::read_to_string(&self.path).unwrap_or_default();
        if raw.trim().is_empty() {
            return Ok(HashMap::new());
        }
        Ok(serde_json::from_str(&raw).unwrap_or_default())
    }
}

#[cfg(windows)]
fn dpapi_protect(data: &[u8]) -> Result<Vec<u8>> {
    use windows::Win32::Foundation::LocalFree;
    use windows::Win32::Foundation::HLOCAL;
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptProtectData(
            &input,
            windows::core::w!("FriendoLauncherVault"),
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
        .context("CryptProtectData failed")?;
        let slice = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        let _ = LocalFree(HLOCAL(output.pbData as *mut _));
        Ok(slice)
    }
}

#[cfg(windows)]
fn dpapi_unprotect(data: &[u8]) -> Result<Vec<u8>> {
    use windows::Win32::Foundation::LocalFree;
    use windows::Win32::Foundation::HLOCAL;
    use windows::Win32::Security::Cryptography::{
        CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptUnprotectData(
            &input,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
        .context("CryptUnprotectData failed")?;
        let slice = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        let _ = LocalFree(HLOCAL(output.pbData as *mut _));
        Ok(slice)
    }
}

#[cfg(not(windows))]
fn dpapi_protect(data: &[u8]) -> Result<Vec<u8>> {
    Ok(data.to_vec())
}

#[cfg(not(windows))]
fn dpapi_unprotect(data: &[u8]) -> Result<Vec<u8>> {
    Ok(data.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpapi_round_trip() {
        let tmp = std::env::temp_dir().join(format!("friendo_vault_test_{}", uuid::Uuid::new_v4()));
        let vault = SecretVault::new(tmp.clone());
        vault.set_secret("steamgriddb_key", "super-secret-token-123").unwrap();
        assert!(vault.has_secret("steamgriddb_key"));
        let raw_file = fs::read_to_string(tmp.join("secrets.dpapi.json")).unwrap();
        assert!(!raw_file.contains("super-secret-token-123"), "secret must be encrypted at rest");
        let got = vault.get_secret("steamgriddb_key").unwrap();
        assert_eq!(got.as_deref(), Some("super-secret-token-123"));
        let _ = fs::remove_dir_all(&tmp);
    }
}
