use anyhow::{bail, Context, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::time::Duration;

pub const DEFAULT_GITHUB_REPO: &str = "creachec/friendo-launcher";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_name: Option<String>,
    pub release_notes: Option<String>,
    pub download_url: Option<String>,
    pub published_at: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Debug, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    name: Option<String>,
    body: Option<String>,
    html_url: Option<String>,
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

fn parse_version_key(v: &str) -> (u32, u32, u32, u8, u32) {
    let trimmed = v.trim().trim_start_matches(['v', 'V']);
    let (core, pre) = trimmed.split_once('-').unwrap_or((trimmed, ""));
    let mut parts = core.split('.').map(|s| s.parse::<u32>().unwrap_or(0));
    let major = parts.next().unwrap_or(0);
    let minor = parts.next().unwrap_or(0);
    let patch = parts.next().unwrap_or(0);

    if pre.is_empty() {
        (major, minor, patch, 1, u32::MAX)
    } else {
        let pre_num = pre
            .rsplit('.')
            .next()
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0);
        (major, minor, patch, 0, pre_num)
    }
}

pub fn is_newer_semver(candidate: &str, current: &str) -> bool {
    parse_version_key(candidate) > parse_version_key(current)
}

/// Checks GitHub Releases API (`/repos/{owner}/{repo}/releases/latest`) for a newer version.
pub async fn check_github_release(
    repo_owner_name: &str,
    current_version: &str,
) -> Result<UpdateCheckResult> {
    let repo = if repo_owner_name.trim().is_empty() {
        DEFAULT_GITHUB_REPO
    } else {
        repo_owner_name.trim()
    };
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let client = Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent(format!("FriendoLauncher/{current_version}"))
        .build()?;

    let res = client
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .context("falha ao consultar GitHub Releases")?;

    if !res.status().is_success() {
        bail!("GitHub Releases retornou HTTP {}", res.status());
    }

    let raw = res.text().await?;
    parse_github_release_json(&raw, current_version)
}

pub fn parse_github_release_json(json_str: &str, current_version: &str) -> Result<UpdateCheckResult> {
    let rel: GitHubRelease = serde_json::from_str(json_str).context("JSON de release inválido")?;
    let latest_clean = rel.tag_name.trim().trim_start_matches(['v', 'V']).to_string();
    let current_clean = current_version.trim().trim_start_matches(['v', 'V']).to_string();

    let installer_asset = rel
        .assets
        .iter()
        .find(|a| {
            let low = a.name.to_lowercase();
            low.ends_with(".exe") || low.ends_with(".msi")
        })
        .map(|a| a.browser_download_url.clone());

    Ok(UpdateCheckResult {
        current_version: current_clean.clone(),
        latest_version: latest_clean.clone(),
        update_available: is_newer_semver(&latest_clean, &current_clean),
        release_name: rel.name,
        release_notes: rel.body,
        download_url: installer_asset.or(rel.html_url),
        published_at: rel.published_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_handles_stable_and_prerelease() {
        assert!(is_newer_semver("v1.1.0", "1.0.0"));
        assert!(is_newer_semver("1.0.0", "1.0.0-beta.2"));
        assert!(is_newer_semver("1.0.0-beta.3", "1.0.0-beta.2"));
        assert!(!is_newer_semver("1.0.0", "1.0.0"));
        assert!(!is_newer_semver("0.9.9", "1.0.0"));
    }

    #[test]
    fn parses_github_release_payload_preferring_windows_installer() {
        let raw = r#"{
            "tag_name": "v1.2.0",
            "name": "Friendo Launcher 1.2.0",
            "body": "Novo overlay e melhorias de Netplay.",
            "html_url": "https://github.com/creachec/friendo-launcher/releases/tag/v1.2.0",
            "published_at": "2026-12-10T12:00:00Z",
            "assets": [
                {"name": "checksums.txt", "browser_download_url": "https://example/checksums.txt"},
                {"name": "FriendoLauncher_1.2.0_x64-setup.exe", "browser_download_url": "https://example/setup.exe"}
            ]
        }"#;
        let res = parse_github_release_json(raw, "1.0.0").unwrap();
        assert!(res.update_available);
        assert_eq!(res.latest_version, "1.2.0");
        assert_eq!(res.download_url.as_deref(), Some("https://example/setup.exe"));
    }
}
