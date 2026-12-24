use crate::models::{RssArticle, RssFeed};
use anyhow::{bail, Context, Result};
use futures_util::future::join_all;
use regex::Regex;
use reqwest::Client;
use std::sync::LazyLock;
use std::time::Duration;

// Compiled once instead of on every article/URL (these run per RSS item).
static YT_ID_RE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?:youtube\.com/(?:watch\?(?:[^#]*&)?v=|shorts/|embed/|live/)|youtu\.be/)([A-Za-z0-9_-]{11})",
    )
    .ok()
});
static IMG_SRC_RE: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r#"(?i)<img[^>]+src=["']([^"']+)["']"#).ok());
static HTML_TAG_RE: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"<[^>]+>").ok());

/// Extracts an 11-character YouTube video ID from standard watch, short, embed, live, or youtu.be URLs.
pub fn extract_youtube_video_id(url: &str) -> Option<String> {
    YT_ID_RE.as_ref()?.captures(url).map(|c| c[1].to_string())
}

/// Default Friendo NOW / iiChannel curated gaming news RSS feeds.
pub fn default_rss_feeds() -> Vec<RssFeed> {
    vec![
        RssFeed {
            id: "ign".into(),
            name: "IGN".into(),
            url: "https://feeds.feedburner.com/ign/games-all".into(),
            icon_url: Some("https://www.ign.com/favicon.ico".into()),
            enabled: true,
        },
        RssFeed {
            id: "nintendo_life".into(),
            name: "Nintendo Life".into(),
            url: "https://www.nintendolife.com/feeds/latest".into(),
            icon_url: Some("https://www.nintendolife.com/favicon.ico".into()),
            enabled: true,
        },
        RssFeed {
            id: "retro_game_corps".into(),
            name: "Retro Game Corps".into(),
            url: "https://retrogamecorps.com/feed/".into(),
            icon_url: Some("https://retrogamecorps.com/favicon.ico".into()),
            enabled: true,
        },
        RssFeed {
            id: "kotaku".into(),
            name: "Kotaku".into(),
            url: "https://kotaku.com/rss".into(),
            icon_url: Some("https://kotaku.com/favicon.ico".into()),
            enabled: true,
        },
    ]
}

/// Parses both RSS 2.0 (`<rss><channel><item>`) and Atom 1.0 (`<feed><entry>`) XML feeds.
pub fn parse_rss_or_atom(xml: &str, feed_name: &str) -> Result<Vec<RssArticle>> {
    let doc = roxmltree::Document::parse(xml).context("XML RSS/Atom inválido")?;
    let root = doc.root_element();
    let mut articles: Vec<RssArticle> = Vec::new();

    if root.has_tag_name("feed") {
        // Atom 1.0
        for entry in root.children().filter(|n| n.has_tag_name("entry")) {
            let title = child_text(entry, "title").unwrap_or_default();
            if title.is_empty() {
                continue;
            }
            let link = entry
                .children()
                .filter(|n| n.has_tag_name("link"))
                .find(|n| {
                    n.attribute("rel")
                        .map(|r| r == "alternate")
                        .unwrap_or(true)
                })
                .and_then(|n| n.attribute("href"))
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
            let raw_summary = child_text(entry, "summary")
                .or_else(|| child_text(entry, "content"))
                .unwrap_or_default();
            let published_at = child_text(entry, "published").or_else(|| child_text(entry, "updated"));
            let image_url = extract_media_image(entry).or_else(|| extract_img_src(&raw_summary));
            let id_seed = child_text(entry, "id").unwrap_or_else(|| format!("{feed_name}:{title}"));

            articles.push(RssArticle {
                id: format!("rss_{:08x}", crc32fast::hash(id_seed.as_bytes())),
                feed_name: feed_name.to_string(),
                title: decode_basic_entities(&title),
                summary: summarize_html(&raw_summary, 260),
                link,
                image_url,
                published_at,
            });
        }
    } else {
        // RSS 2.0 (or RDF)
        for item in doc.descendants().filter(|n| n.has_tag_name("item")) {
            let title = child_text(item, "title").unwrap_or_default();
            if title.is_empty() {
                continue;
            }
            let link = child_text(item, "link").unwrap_or_default();
            let raw_summary = child_text(item, "description")
                .or_else(|| child_text(item, "encoded"))
                .unwrap_or_default();
            let published_at = child_text(item, "pubDate").or_else(|| child_text(item, "date"));
            let image_url = extract_media_image(item).or_else(|| extract_img_src(&raw_summary));
            let id_seed = child_text(item, "guid")
                .or_else(|| if !link.is_empty() { Some(link.clone()) } else { None })
                .unwrap_or_else(|| format!("{feed_name}:{title}"));

            articles.push(RssArticle {
                id: format!("rss_{:08x}", crc32fast::hash(id_seed.as_bytes())),
                feed_name: feed_name.to_string(),
                title: decode_basic_entities(&title),
                summary: summarize_html(&raw_summary, 260),
                link,
                image_url,
                published_at,
            });
        }
    }

    Ok(articles)
}

fn child_text(parent: roxmltree::Node<'_, '_>, tag_name: &str) -> Option<String> {
    parent
        .children()
        .find(|n| n.tag_name().name().eq_ignore_ascii_case(tag_name))
        .and_then(|n| n.text())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn extract_media_image(node: roxmltree::Node<'_, '_>) -> Option<String> {
    for desc in node.descendants() {
        let tag = desc.tag_name().name();
        if tag.eq_ignore_ascii_case("thumbnail") || tag.eq_ignore_ascii_case("content") {
            if let Some(url) = desc.attribute("url") {
                let medium = desc.attribute("medium").unwrap_or("");
                let mime = desc.attribute("type").unwrap_or("");
                if tag.eq_ignore_ascii_case("thumbnail")
                    || medium == "image"
                    || mime.starts_with("image/")
                    || looks_like_image_url(url)
                {
                    return Some(url.trim().to_string());
                }
            }
        } else if tag.eq_ignore_ascii_case("enclosure") {
            let mime = desc.attribute("type").unwrap_or("");
            if let Some(url) = desc.attribute("url") {
                if mime.starts_with("image/") || looks_like_image_url(url) {
                    return Some(url.trim().to_string());
                }
            }
        }
    }
    None
}

fn looks_like_image_url(url: &str) -> bool {
    let low = url.to_lowercase();
    low.contains(".jpg") || low.contains(".jpeg") || low.contains(".png") || low.contains(".webp")
}

fn extract_img_src(html: &str) -> Option<String> {
    IMG_SRC_RE.as_ref()?.captures(html).map(|c| c[1].trim().to_string())
}

fn summarize_html(raw: &str, max_chars: usize) -> String {
    let stripped = match HTML_TAG_RE.as_ref() {
        Some(re) => re.replace_all(raw, " "),
        None => std::borrow::Cow::Borrowed(raw),
    };
    let decoded = decode_basic_entities(&stripped);
    let collapsed = decoded.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= max_chars {
        collapsed
    } else {
        let mut out: String = collapsed.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

fn decode_basic_entities(s: &str) -> String {
    // `&amp;` goes last, so an escaped entity like `&amp;lt;` decodes once to `&lt;`, not to `<`.
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
}

pub async fn fetch_rss_feed(feed: &RssFeed) -> Result<Vec<RssArticle>> {
    let client = Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent("FriendoLauncher/1.0")
        .build()?;
    let res = client.get(&feed.url).send().await?;
    if !res.status().is_success() {
        bail!("feed {} retornou HTTP {}", feed.name, res.status());
    }
    let xml = res.text().await?;
    parse_rss_or_atom(&xml, &feed.name)
}

pub async fn fetch_all_rss_feeds(feeds: &[RssFeed]) -> Vec<RssArticle> {
    let enabled: Vec<&RssFeed> = feeds.iter().filter(|f| f.enabled).collect();
    let futs = enabled.into_iter().map(|f| fetch_rss_feed(f));
    let results = join_all(futs).await;

    let mut all = Vec::new();
    for res in results {
        if let Ok(items) = res {
            all.extend(items.into_iter().take(15));
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn youtube_video_id_extractor() {
        assert_eq!(
            extract_youtube_video_id("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42s").as_deref(),
            Some("dQw4w9WgXcQ")
        );
        assert_eq!(
            extract_youtube_video_id("https://youtu.be/dQw4w9WgXcQ").as_deref(),
            Some("dQw4w9WgXcQ")
        );
        assert_eq!(
            extract_youtube_video_id("https://www.youtube.com/shorts/abcdefghijk").as_deref(),
            Some("abcdefghijk")
        );
    }

    #[test]
    fn entities_are_decoded_only_once() {
        assert_eq!(decode_basic_entities("Tom &amp; Jerry"), "Tom & Jerry");
        assert_eq!(decode_basic_entities("&amp;lt;b&amp;gt;"), "&lt;b&gt;");
        assert_eq!(decode_basic_entities("a &lt; b"), "a < b");
    }

    #[test]
    fn parse_rss_2_and_atom_feeds() {
        let rss = r#"<?xml version="1.0" encoding="UTF-8"?>
        <rss version="2.0" xmlns:media="http://search.yahoo.com/mrss/">
          <channel>
            <title>IGN</title>
            <item>
              <title>Expedition 33 Review &amp; Showcase</title>
              <link>https://ign.com/articles/exp33</link>
              <description>&lt;p&gt;A brilliant &lt;b&gt;turn-based&lt;/b&gt; RPG!&lt;/p&gt;</description>
              <pubDate>Tue, 02 Dec 2026 12:00:00 GMT</pubDate>
              <media:thumbnail url="https://assets.ign.com/exp33.jpg"/>
            </item>
          </channel>
        </rss>"#;

        let rss_items = parse_rss_or_atom(rss, "IGN").unwrap();
        assert_eq!(rss_items.len(), 1);
        assert_eq!(rss_items[0].title, "Expedition 33 Review & Showcase");
        assert_eq!(rss_items[0].summary, "A brilliant turn-based RPG!");
        assert_eq!(
            rss_items[0].image_url.as_deref(),
            Some("https://assets.ign.com/exp33.jpg")
        );

        let atom = r#"<?xml version="1.0" encoding="utf-8"?>
        <feed xmlns="http://www.w3.org/2005/Atom">
          <title>Retro Game Corps</title>
          <entry>
            <id>tag:rgc,2026:1</id>
            <title>Handheld Guide 2026</title>
            <link rel="alternate" href="https://retrogamecorps.com/guide"/>
            <summary>Best Windows launchers &amp; retro setups.</summary>
            <published>2026-12-01T15:00:00Z</published>
          </entry>
        </feed>"#;

        let atom_items = parse_rss_or_atom(atom, "Retro Game Corps").unwrap();
        assert_eq!(atom_items.len(), 1);
        assert_eq!(atom_items[0].title, "Handheld Guide 2026");
        assert_eq!(atom_items[0].link, "https://retrogamecorps.com/guide");
        assert_eq!(atom_items[0].summary, "Best Windows launchers & retro setups.");
    }
}
