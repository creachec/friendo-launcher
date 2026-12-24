//! What a source's link is and how the launcher gets it. Nothing here opens the network.
use reqwest::Url;
use serde::{Deserialize, Serialize};
use std::net::IpAddr;

const MAX_LINK: usize = 16 * 1024;

/// Hosts whose links are web pages with their own download button (timers, ads,
/// sign-ins). They open in the browser; the launcher does not work around the page.
const PAGE_HOSTS: &[&str] = &[
    "1fichier.com", "buzzheavier.com", "datanodes.to", "drive.google.com", "filekeeper.net", "fuckingfast.co",
    "gofile.io", "mediafire.com", "mega.nz", "qiwi.gg", "rapidgator.net", "rootz.so", "vikingfile.com",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LinkKind {
    /// Magnet link or `.torrent` file.
    Torrent,
    /// A file the launcher downloads by itself.
    #[default]
    Direct,
    /// A page that only works in the browser.
    Page,
}

pub fn is_private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            v4.is_private() || v4.is_loopback() || v4.is_link_local() || v4.is_unspecified() || v4.is_broadcast()
                || v4.is_multicast() || (a == 100 && (64..128).contains(&b)) || a == 0
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_private_ip(v4.into());
            }
            let first = v6.segments()[0];
            v6.is_loopback() || v6.is_unspecified() || v6.is_multicast() || (first & 0xfe00) == 0xfc00 || (first & 0xffc0) == 0xfe80
        }
    }
}

/// An http(s) address on the internet: no sign-in inside the URL and no address of this
/// PC or of the home network, which a source has no business reaching.
pub fn web_url(raw: &str) -> Option<Url> {
    let raw = raw.trim();
    if raw.is_empty() || raw.len() > MAX_LINK {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    allowed_url(&url).then_some(url)
}

pub fn allowed_url(url: &Url) -> bool {
    if !matches!(url.scheme(), "http" | "https") || !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    let Some(host) = url.host_str() else { return false };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if let Ok(ip) = host.trim_start_matches('[').trim_end_matches(']').parse::<IpAddr>() {
        return !is_private_ip(ip);
    }
    host.contains('.') && !host.ends_with(".localhost") && !host.ends_with(".local") && !host.ends_with(".internal")
}

fn valid_magnet(raw: &str) -> bool {
    let Ok(url) = Url::parse(raw) else { return false };
    url.scheme() == "magnet"
        && url.query_pairs().any(|(k, v)| {
            k == "xt"
                && v.strip_prefix("urn:btih:").is_some_and(|h| {
                    (h.len() == 40 && h.bytes().all(|b| b.is_ascii_hexdigit()))
                        || (h.len() == 32 && h.bytes().all(|b| b.is_ascii_alphanumeric()))
                })
        })
}

fn on_host(url: &Url, host: &str) -> bool {
    url.host_str().is_some_and(|h| h == host || h.strip_suffix(host).is_some_and(|rest| rest.ends_with('.')))
}

/// `None` for links the launcher neither downloads nor opens.
pub fn classify(raw: &str) -> Option<LinkKind> {
    let raw = raw.trim();
    if raw.len() > MAX_LINK {
        return None;
    }
    if raw.get(..7).is_some_and(|p| p.eq_ignore_ascii_case("magnet:")) {
        return valid_magnet(raw).then_some(LinkKind::Torrent);
    }
    let url = web_url(raw)?;
    if url.path().to_ascii_lowercase().ends_with(".torrent") {
        return Some(LinkKind::Torrent);
    }
    if PAGE_HOSTS.iter().any(|h| on_host(&url, h)) {
        return Some(LinkKind::Page);
    }
    Some(LinkKind::Direct)
}

pub fn is_magnet(raw: &str) -> bool {
    raw.trim().get(..7).is_some_and(|p| p.eq_ignore_ascii_case("magnet:"))
}

/// Where the file of a direct link is. Pixeldrain has a documented public API for it.
pub fn file_url(raw: &str) -> Option<Url> {
    let url = web_url(raw)?;
    if on_host(&url, "pixeldrain.com") {
        if let Some(id) = url.path().strip_prefix("/u/").map(|s| s.trim_end_matches('/')) {
            if !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
                return Url::parse(&format!("https://pixeldrain.com/api/file/{id}?download")).ok();
            }
        }
    }
    Some(url)
}

/// The name shown for a link: its site, or "Torrent".
pub fn label(raw: &str) -> String {
    if classify(raw) == Some(LinkKind::Torrent) {
        return "Torrent".into();
    }
    web_url(raw)
        .and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_string()))
        .unwrap_or_else(|| "Link".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_the_links_sources_use() {
        let hash = "0123456789abcdef0123456789abcdef01234567";
        assert_eq!(classify(&format!("magnet:?xt=urn:btih:{hash}&dn=Demo")), Some(LinkKind::Torrent));
        assert_eq!(classify("magnet:?dn=sem-hash"), None);
        assert_eq!(classify("magnet:?xt=urn:btih:curto"), None);
        assert_eq!(classify("https://example.org/a/demo.torrent?x=1"), Some(LinkKind::Torrent));
        assert_eq!(classify("https://example.org/demo.zip"), Some(LinkKind::Direct));
        assert_eq!(classify("https://www.mediafire.com/file/x/demo.zip/file"), Some(LinkKind::Page));
        assert_eq!(classify("https://notmediafire.com/demo.zip"), Some(LinkKind::Direct));
    }

    #[test]
    fn refuses_other_schemes_and_addresses_of_this_network() {
        for bad in [
            "file:///C:/Windows/System32/calc.exe", "javascript:alert(1)", "ftp://example.org/a", r"\\host\share\a.exe", "",
            "http://localhost/a", "http://127.0.0.1/a", "http://2130706433/a", "http://[::1]/a", "http://192.168.0.1/a",
            "http://10.1.2.3/a", "http://100.100.100.100/a", "http://[::ffff:127.0.0.1]/a", "http://nas/a", "http://nas.local/a",
            "https://user:pass@example.org/a",
        ] {
            assert_eq!(classify(bad), None, "{bad}");
        }
        assert!(web_url("https://example.org/a").is_some());
    }

    #[test]
    fn pixeldrain_pages_become_their_public_file_address() {
        assert_eq!(file_url("https://pixeldrain.com/u/AbC123").unwrap().as_str(), "https://pixeldrain.com/api/file/AbC123?download");
        assert_eq!(file_url("https://pixeldrain.com/u/../x").unwrap().as_str(), "https://pixeldrain.com/x");
        assert_eq!(label("https://www.example.org/x"), "example.org");
    }
}
