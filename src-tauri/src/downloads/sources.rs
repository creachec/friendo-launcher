//! The user's sources: added by address, kept on this PC, read again when they get old.
use super::link::{self, LinkKind};
use super::matcher::{GameKey, Query};
use super::net::Net;
use super::source::{self, Entry, Feed, Loaded, Mirror};
use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

const MAX_SOURCES: usize = 50;
const OLD_AFTER_MS: i64 = 24 * 60 * 60 * 1000;
const MAX_RESULTS: usize = 100;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceInfo {
    pub id: String,
    pub url: String,
    pub name: String,
    pub count: usize,
    pub added_at: i64,
    pub updated_at: i64,
    /// Why the last refresh failed; the list from before still works.
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MirrorView {
    pub kind: LinkKind,
    pub label: String,
    pub parts: usize,
    /// Only for pages, which the browser opens.
    pub url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OptionView {
    pub source_id: String,
    pub source_name: String,
    pub index: usize,
    pub title: String,
    pub file_size: String,
    pub uploaded_at: i64,
    pub platform: Option<String>,
    pub mirrors: Vec<MirrorView>,
}

type SaveList = Box<dyn Fn(&[SourceInfo]) + Send + Sync>;

pub struct Sources {
    folder: PathBuf,
    net: Net,
    list: Mutex<Vec<SourceInfo>>,
    loaded: Mutex<HashMap<String, Arc<Loaded>>>,
    /// Serializes disk writes/deletes and list persistence against concurrent refresh/remove.
    disk_lock: Mutex<()>,
    save: SaveList,
}

fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Sources {
    pub fn new(list: Vec<SourceInfo>, folder: PathBuf, net: Net, save: SaveList) -> Self {
        Self { folder, net, list: Mutex::new(list), loaded: Mutex::default(), disk_lock: Mutex::new(()), save }
    }

    pub fn list(&self) -> Vec<SourceInfo> {
        lock(&self.list).clone()
    }

    fn file(&self, id: &str) -> PathBuf {
        let safe: String = id.chars().filter(char::is_ascii_alphanumeric).collect();
        self.folder.join(format!("{safe}.json"))
    }

    fn write(&self, id: &str, feed: &Feed) -> Result<()> {
        std::fs::create_dir_all(&self.folder)?;
        let part = self.file(id).with_extension(format!("{}.part", uuid::Uuid::new_v4().simple()));
        if let Err(e) = std::fs::write(&part, serde_json::to_vec(feed)?) {
            let _ = std::fs::remove_file(&part);
            return Err(e.into());
        }
        if let Err(e) = std::fs::rename(&part, self.file(id)) {
            let _ = std::fs::remove_file(&part);
            return Err(e.into());
        }
        Ok(())
    }

    async fn fetch(&self, url: &str) -> Result<Arc<Loaded>> {
        let url = self.net.file_url(url)?;
        let bytes = self.net.get_limited(url, source::MAX_FEED_BYTES).await?;
        tokio::task::spawn_blocking(move || source::parse(&bytes).map(|feed| Arc::new(Loaded::new(feed)))).await?
    }

    pub async fn add(&self, raw: &str) -> Result<SourceInfo> {
        self.add_normalized(source::normalize_url(raw)?.to_string()).await
    }

    async fn add_normalized(&self, url: String) -> Result<SourceInfo> {
        let refuse = |list: &[SourceInfo]| {
            if list.iter().any(|s| s.url == url) {
                bail!("{}", crate::i18n::msg("err.downloads.source_already_added"));
            }
            if list.len() >= MAX_SOURCES {
                bail!(
                    "{}",
                    crate::i18n::msg_params(
                        "err.downloads.source_limit",
                        serde_json::json!({ "max": MAX_SOURCES })
                    )
                );
            }
            Ok(())
        };
        refuse(&lock(&self.list))?;
        let loaded = self.fetch(&url).await?;
        let info = SourceInfo {
            id: uuid::Uuid::new_v4().simple().to_string(),
            url: url.clone(),
            name: loaded.feed.name.clone(),
            count: loaded.feed.entries.len(),
            added_at: now(),
            updated_at: now(),
            error: None,
        };
        {
            let _disk = lock(&self.disk_lock);
            refuse(&lock(&self.list))?;
            self.write(&info.id, &loaded.feed)?;
            let mut list = lock(&self.list);
            list.push(info.clone());
            lock(&self.loaded).insert(info.id.clone(), loaded);
            (self.save)(&list);
        }
        Ok(info)
    }

    pub fn remove(&self, id: &str) {
        let _disk = lock(&self.disk_lock);
        let mut list = lock(&self.list);
        list.retain(|s| s.id != id);
        (self.save)(&list);
        drop(list);
        lock(&self.loaded).remove(id);
        let _ = std::fs::remove_file(self.file(id));
    }

    /// Reads the sources again: one, all, or only the ones older than a day.
    pub async fn refresh(&self, only: Option<&str>, old_only: bool) {
        let wanted: Vec<SourceInfo> = self
            .list()
            .into_iter()
            .filter(|s| only.is_none_or(|id| s.id == id) && (!old_only || now() - s.updated_at > OLD_AFTER_MS))
            .collect();
        for s in wanted {
            let fetched = self.fetch(&s.url).await;
            let _disk = lock(&self.disk_lock);
            if !lock(&self.list).iter().any(|k| k.id == s.id) {
                continue;
            }
            let result = fetched.and_then(|loaded| {
                self.write(&s.id, &loaded.feed)?;
                Ok(loaded)
            });
            let mut list = lock(&self.list);
            let Some(info) = list.iter_mut().find(|k| k.id == s.id) else { continue };
            match result {
                Ok(loaded) => {
                    info.name = loaded.feed.name.clone();
                    info.count = loaded.feed.entries.len();
                    info.updated_at = now();
                    info.error = None;
                    lock(&self.loaded).insert(s.id.clone(), loaded);
                }
                Err(e) => info.error = Some(e.to_string()),
            }
            (self.save)(&list);
        }
    }

    /// Reads the disk the first time each source is used.
    fn load(&self, id: &str) -> Option<Arc<Loaded>> {
        if let Some(found) = lock(&self.loaded).get(id) {
            return Some(found.clone());
        }
        let feed: Feed = serde_json::from_slice(&std::fs::read(self.file(id)).ok()?).ok()?;
        let loaded = Arc::new(Loaded::new(feed));
        Some(lock(&self.loaded).entry(id.to_string()).or_insert_with(|| loaded).clone())
    }

    /// Every source with its downloads: id, name, when it was read.
    pub fn all(&self) -> Vec<(String, String, i64, Arc<Loaded>)> {
        self.list().into_iter().filter_map(|s| Some((s.id.clone(), s.name, s.updated_at, self.load(&s.id)?))).collect()
    }

    fn view(info: &SourceInfo, index: usize, e: &Entry) -> OptionView {
        let mirrors = e
            .mirrors
            .iter()
            .filter_map(|m| {
                let first = m.uris.first()?;
                let kind = link::classify(first)?;
                Some(MirrorView { kind, label: link::label(first), parts: m.uris.len(), url: (kind == LinkKind::Page).then(|| first.clone()) })
            })
            .collect();
        OptionView {
            source_id: info.id.clone(),
            source_name: info.name.clone(),
            index,
            title: e.title.clone(),
            file_size: e.file_size.clone(),
            uploaded_at: e.uploaded_at,
            platform: e.platform.clone(),
            mirrors,
        }
    }

    pub fn for_game(&self, game: &GameKey) -> Vec<OptionView> {
        let mut out = Vec::new();
        for info in self.list() {
            let Some(loaded) = self.load(&info.id) else { continue };
            out.extend(loaded.for_game(game).into_iter().take(MAX_RESULTS).map(|i| Self::view(&info, i, &loaded.feed.entries[i])));
        }
        out
    }

    pub fn search(&self, text: &str) -> Vec<OptionView> {
        let query = Query::new(text);
        let mut found = Vec::new();
        for info in self.list() {
            let Some(loaded) = self.load(&info.id) else { continue };
            for (score, i) in loaded.search(&query) {
                found.push((score, loaded.feed.entries[i].uploaded_at, info.clone(), loaded.clone(), i));
            }
        }
        found.sort_by_key(|(score, date, ..)| std::cmp::Reverse((*score, *date)));
        found.truncate(MAX_RESULTS);
        found.into_iter().map(|(_, _, info, loaded, i)| Self::view(&info, i, &loaded.feed.entries[i])).collect()
    }

    /// The entry the user picked. The title is checked because a refresh can move entries.
    pub fn pick(&self, source_id: &str, index: usize, title: &str, mirror: usize) -> Result<(String, Entry, Mirror)> {
        let info = self
            .list()
            .into_iter()
            .find(|s| s.id == source_id)
            .ok_or_else(|| anyhow!(crate::i18n::msg("err.downloads.source_removed")))?;
        let loaded = self
            .load(source_id)
            .ok_or_else(|| anyhow!(crate::i18n::msg("err.downloads.source_refresh_first")))?;
        let entry = loaded
            .feed
            .entries
            .get(index)
            .filter(|e| e.title == title)
            .ok_or_else(|| anyhow!(crate::i18n::msg("err.downloads.source_changed")))?;
        let mirror = entry
            .mirrors
            .get(mirror)
            .ok_or_else(|| anyhow!(crate::i18n::msg("err.downloads.mirror_gone")))?;
        Ok((info.name, entry.clone(), mirror.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::downloads::http::tests::server;

    #[tokio::test]
    async fn adds_searches_survives_a_restart_and_removes() {
        let json = r#"{"name":"Livres","downloads":[
            {"title":"Nave Livre v1.0","uris":["https://example.org/nave.zip","https://gofile.io/d/x"],"uploadDate":"2026-01-01","fileSize":"1 MB"},
            {"title":"Outro","uris":["https://example.org/o.zip"],"uploadDate":"2026-01-01","fileSize":"1 MB"}]}"#;
        let base = server(json.as_bytes().to_vec(), Arc::default()).await;
        let dir = std::env::temp_dir().join(format!("friendo-src-{}", uuid::Uuid::new_v4()));
        let saved: Arc<Mutex<Vec<SourceInfo>>> = Arc::default();
        let open = |list: Vec<SourceInfo>| {
            let s = saved.clone();
            Sources::new(list, dir.clone(), Net::for_tests(), Box::new(move |l| *s.lock().unwrap() = l.to_vec()))
        };
        let sources = open(vec![]);
        assert!(sources.add(&format!("{base}/f.json")).await.is_err(), "an address of this PC");
        let info = sources.add_normalized(format!("{base}/f.json")).await.unwrap();
        assert_eq!((info.name.as_str(), info.count), ("Livres", 2));
        assert!(sources.add_normalized(format!("{base}/f.json")).await.is_err(), "twice");
        assert!(sources.add_normalized(format!("{base}/sumiu")).await.is_err());

        let sources = open(saved.lock().unwrap().clone());
        let found = sources.for_game(&GameKey::pc("Nave Livre", None));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].mirrors[1].url.as_deref(), Some("https://gofile.io/d/x"));
        assert_eq!(found[0].mirrors[0].url, None);
        assert_eq!(sources.search("nav")[0].title, "Nave Livre v1.0");
        assert!(sources.pick(&info.id, 0, "Nave Livre v1.0", 0).is_ok());
        assert!(sources.pick(&info.id, 1, "Nave Livre v1.0", 0).is_err(), "the list moved");
        assert!(sources.pick(&info.id, 0, "Nave Livre v1.0", 9).is_err());

        sources.refresh(Some(&info.id), false).await;
        assert_eq!(sources.list()[0].error, None);
        sources.remove(&info.id);
        assert!(saved.lock().unwrap().is_empty() && sources.search("nav").is_empty());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
