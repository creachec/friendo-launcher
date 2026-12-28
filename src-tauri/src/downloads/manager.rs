//! The download queue: what runs, what waits, what was paused, and what survives a restart.
//!
//! Every download has its own working folder (`.friendo-<id>`) inside the folder the user
//! chose, renamed to the game's name when it ends. So an unfinished game never looks
//! installed, and cancelling only ever deletes a folder this module created.
use super::extract::{self, Method, Percent, Unfinished};
use super::files::{self, FoundFiles};
use super::http::{self, Fatal, IsPage, Part, Progress, Stopped};
use super::link::{self, LinkKind};
use super::net::Net;
use super::source::Mirror;
use super::torrent::{self, Engine, NeedsChoice, TorrentFile};
use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

pub const MAX_ACTIVE: usize = 3;
const MIN_LIMIT_KBPS: u32 = 64;
/// More files than this are not offered one by one.
const MAX_LISTED_FILES: usize = 3000;
const SAVE_EVERY: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    #[default]
    Queued,
    /// The torrent is open and waits for the user to pick its files.
    Choosing,
    Downloading,
    Paused,
    Extracting,
    Completed,
    Failed,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Item {
    pub id: String,
    pub title: String,
    /// The library game it was started from.
    pub game_id: Option<String>,
    pub source_name: String,
    pub kind: LinkKind,
    pub label: String,
    pub password: Option<String>,
    pub status: Status,
    pub error: Option<String>,
    /// Set when the link turned out to be a page for the browser.
    pub page_url: Option<String>,
    /// The folder the user chose; the download is a folder inside it.
    pub parent: PathBuf,
    /// The finished download's folder.
    pub folder: Option<PathBuf>,
    pub parts: Vec<Part>,
    pub torrent_hash: Option<String>,
    /// Everything is on disk; only the last rename is missing.
    pub complete: bool,
    pub done_bytes: u64,
    pub total_bytes: Option<u64>,
    pub created_at: i64,
    pub finished_at: Option<i64>,
    /// The library game made from it.
    pub library_game_id: Option<String>,
    /// Stop to ask which files before downloading.
    #[serde(default)]
    pub ask_files: bool,
    /// What is inside the torrent; empty until it is known, or when it is too much to list.
    #[serde(default)]
    pub torrent_files: Vec<TorrentFile>,
    /// The files picked; all when missing.
    #[serde(default)]
    pub only_files: Option<Vec<usize>>,
    /// A HatchZip extraction that did not end.
    #[serde(default)]
    pub unfinished: Option<Unfinished>,
}

impl Item {
    fn working_folder(&self) -> PathBuf {
        self.parent.join(format!(".friendo-{}", self.id))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub folder: PathBuf,
    pub max_active: usize,
    /// Kilobytes per second for all downloads together; 0 is no limit.
    pub limit_kbps: u32,
}

impl Default for Settings {
    fn default() -> Self {
        let base = dirs::download_dir().or_else(dirs::home_dir).unwrap_or_else(std::env::temp_dir);
        Self { folder: base.join("Friendo Launcher"), max_active: 1, limit_kbps: 0 }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub settings: Settings,
    pub items: Vec<Item>,
}

/// What the screens show.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemView {
    pub id: String,
    pub title: String,
    pub game_id: Option<String>,
    pub source_name: String,
    pub kind: LinkKind,
    pub label: String,
    pub password: Option<String>,
    pub status: Status,
    /// Looking for the torrent, or checking what is already on disk.
    pub checking: bool,
    pub error: Option<String>,
    pub page_url: Option<String>,
    pub folder: Option<String>,
    pub done_bytes: u64,
    pub total_bytes: Option<u64>,
    pub speed: u64,
    pub peers: usize,
    pub finished_at: Option<i64>,
    pub library_game_id: Option<String>,
    pub extract_percent: Option<u64>,
    /// How many files the torrent has, and how many were picked.
    pub file_count: usize,
    pub picked_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub items: Vec<ItemView>,
    pub folder: String,
    pub max_active: usize,
    pub limit_kbps: u32,
    pub free_bytes: Option<u64>,
}

pub struct NewDownload {
    pub title: String,
    pub game_id: Option<String>,
    pub source_name: String,
    pub mirror: Mirror,
    pub password: Option<String>,
    pub ask_files: bool,
}

/// The files of a torrent and which are picked.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileChoice {
    pub files: Vec<TorrentFile>,
    pub picked: Vec<usize>,
}

#[derive(Default)]
struct Live {
    checking: AtomicBool,
    done: AtomicU64,
    /// 0 while unknown.
    total: AtomicU64,
    speed: AtomicU64,
    peers: AtomicU64,
}

struct Running {
    stop: CancellationToken,
    live: Arc<Live>,
}

struct State {
    saved: Saved,
    running: HashMap<String, Running>,
    /// Removed while running: deleted when its task ends.
    removing: Vec<String>,
    extracting: HashMap<String, Percent>,
}

pub struct Hooks {
    pub save: Box<dyn Fn(&Saved) + Send + Sync>,
    pub changed: Box<dyn Fn(Snapshot) + Send + Sync>,
}

pub struct Manager {
    state: Mutex<State>,
    /// Serializes snapshot capture + persistence so older saves never overwrite newer ones.
    save_lock: Mutex<()>,
    net: Net,
    engine: Engine,
    hooks: Hooks,
    runtime: tokio::runtime::Handle,
}

fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

impl Manager {
    pub fn new(mut saved: Saved, data_dir: &Path, net: Net, hooks: Hooks, runtime: tokio::runtime::Handle) -> Arc<Self> {
        saved.settings.max_active = saved.settings.max_active.clamp(1, MAX_ACTIVE);
        for item in &mut saved.items {
            match item.status {
                // The launcher closed in the middle: continue.
                Status::Downloading => item.status = Status::Queued,
                Status::Extracting => item.status = Status::Completed,
                _ => {}
            }
        }
        let allow_local = net.is_local();
        Arc::new(Self {
            state: Mutex::new(State { saved, running: HashMap::new(), removing: vec![], extracting: HashMap::new() }),
            save_lock: Mutex::new(()),
            net,
            engine: Engine::new_with_local(data_dir.join("torrents"), allow_local),
            hooks,
            runtime,
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn snapshot(&self) -> Snapshot {
        let st = self.state();
        let items = st
            .saved
            .items
            .iter()
            .filter(|i| !st.removing.contains(&i.id))
            .map(|i| {
                let live = st.running.get(&i.id).map(|r| &r.live);
                let get = |f: fn(&Live) -> &AtomicU64| live.map(|l| f(l).load(Relaxed)).filter(|v| *v > 0);
                ItemView {
                    id: i.id.clone(),
                    title: i.title.clone(),
                    game_id: i.game_id.clone(),
                    source_name: i.source_name.clone(),
                    kind: i.kind,
                    label: i.label.clone(),
                    password: i.password.clone(),
                    status: i.status,
                    checking: live.is_some_and(|l| l.checking.load(Relaxed)),
                    error: i.error.clone(),
                    page_url: i.page_url.clone(),
                    folder: i.folder.as_ref().map(|p| p.to_string_lossy().into_owned()),
                    done_bytes: get(|l| &l.done).unwrap_or(i.done_bytes),
                    total_bytes: get(|l| &l.total).or(i.total_bytes),
                    speed: get(|l| &l.speed).unwrap_or(0),
                    peers: get(|l| &l.peers).unwrap_or(0) as usize,
                    finished_at: i.finished_at,
                    library_game_id: i.library_game_id.clone(),
                    extract_percent: st.extracting.get(&i.id).map(|p| p.load(Relaxed)),
                    file_count: i.torrent_files.len(),
                    picked_count: i.only_files.as_ref().map_or(i.torrent_files.len(), Vec::len),
                }
            })
            .collect();
        Snapshot {
            items,
            folder: st.saved.settings.folder.to_string_lossy().into_owned(),
            max_active: st.saved.settings.max_active,
            limit_kbps: st.saved.settings.limit_kbps,
            free_bytes: None,
        }
    }

    pub fn snapshot_with_space(&self) -> Snapshot {
        let mut snapshot = self.snapshot();
        snapshot.free_bytes = files::free_space(Path::new(&snapshot.folder));
        snapshot
    }

    fn save(&self) {
        let _guard = self.save_lock.lock().unwrap_or_else(|e| e.into_inner());
        let saved = self.state().saved.clone();
        (self.hooks.save)(&saved);
    }

    fn emit(&self) {
        (self.hooks.changed)(self.snapshot());
    }

    fn save_and_emit(&self) {
        self.save();
        self.emit();
    }

    fn update<R>(&self, id: &str, f: impl FnOnce(&mut Item) -> R) -> Option<R> {
        self.state().saved.items.iter_mut().find(|i| i.id == id).map(f)
    }

    fn item(&self, id: &str) -> Result<Item> {
        self.state()
            .saved
            .items
            .iter()
            .find(|i| i.id == id)
            .cloned()
            .ok_or_else(|| anyhow!(crate::i18n::msg("err.downloads.not_in_list")))
    }

    pub fn set_settings(self: &Arc<Self>, folder: &str, max_active: usize, limit_kbps: u32) -> Result<()> {
        let folder = PathBuf::from(folder.trim());
        if !folder.is_absolute() {
            bail!("{}", crate::i18n::msg("err.downloads.pick_local_folder"));
        }
        std::fs::create_dir_all(&folder).context(crate::i18n::msg("err.downloads.folder_unusable"))?;
        self.state().saved.settings = Settings { folder, max_active: max_active.clamp(1, MAX_ACTIVE), limit_kbps: if limit_kbps == 0 { 0 } else { limit_kbps.max(MIN_LIMIT_KBPS) } };
        self.save_and_emit();
        self.schedule();
        Ok(())
    }

    pub fn start(self: &Arc<Self>, new: NewDownload) -> Result<String> {
        let first = new
            .mirror
            .uris
            .first()
            .ok_or_else(|| anyhow!(crate::i18n::msg("err.downloads.no_link")))?;
        let kind = link::classify(first).ok_or_else(|| anyhow!(crate::i18n::msg("err.downloads.link_not_allowed")))?;
        if kind == LinkKind::Page {
            bail!("{}", crate::i18n::msg("err.downloads.opens_in_browser"));
        }
        self.add(new, kind)
    }

    fn add(self: &Arc<Self>, new: NewDownload, kind: LinkKind) -> Result<String> {
        let id = uuid::Uuid::new_v4().simple().to_string();
        {
            let mut st = self.state();
            let same = |i: &Item| i.status != Status::Completed && i.parts.iter().map(|p| &p.uri).eq(new.mirror.uris.iter());
            if st.saved.items.iter().any(same) {
                bail!("{}", crate::i18n::msg("err.downloads.already_in_list"));
            }
            let parent = st.saved.settings.folder.clone();
            std::fs::create_dir_all(&parent).context(crate::i18n::msg("err.downloads.folder_create_failed"))?;
            st.saved.items.push(Item {
                id: id.clone(),
                title: new.title,
                game_id: new.game_id,
                source_name: new.source_name,
                kind,
                label: link::label(&new.mirror.uris[0]),
                password: new.password,
                status: Status::Queued,
                error: None,
                page_url: None,
                parent,
                folder: None,
                parts: new.mirror.uris.into_iter().map(|uri| Part { uri, ..Default::default() }).collect(),
                torrent_hash: None,
                complete: false,
                done_bytes: 0,
                total_bytes: None,
                created_at: now(),
                finished_at: None,
                library_game_id: None,
                ask_files: new.ask_files,
                torrent_files: vec![],
                only_files: None,
                unfinished: None,
            });
        }
        self.save_and_emit();
        self.schedule();
        Ok(id)
    }

    pub fn pause(&self, id: &str) -> Result<()> {
        self.update(id, |i| {
            if matches!(i.status, Status::Queued | Status::Downloading) {
                i.status = Status::Paused;
            }
        })
        .ok_or_else(|| anyhow!(crate::i18n::msg("err.downloads.not_in_list")))?;
        if let Some(r) = self.state().running.get(id) {
            r.stop.cancel();
        }
        self.save_and_emit();
        Ok(())
    }

    /// Continues a paused download, or tries a failed one again.
    pub fn resume(self: &Arc<Self>, id: &str) -> Result<()> {
        self.update(id, |i| {
            if matches!(i.status, Status::Paused | Status::Failed) {
                i.status = Status::Queued;
                i.error = None;
                i.page_url = None;
            }
        })
        .ok_or_else(|| anyhow!(crate::i18n::msg("err.downloads.not_in_list")))?;
        self.save_and_emit();
        self.schedule();
        Ok(())
    }

    pub fn file_choice(&self, id: &str) -> Result<FileChoice> {
        let item = self.item(id)?;
        let picked = item.only_files.unwrap_or_else(|| (0..item.torrent_files.len()).collect());
        Ok(FileChoice { files: item.torrent_files, picked })
    }

    /// Downloads only these files of the torrent. Works before it starts and in the middle.
    pub async fn choose_files(self: &Arc<Self>, id: &str, mut picked: Vec<usize>) -> Result<()> {
        let item = self.item(id)?;
        if item.complete || matches!(item.status, Status::Completed | Status::Extracting) {
            bail!("{}", crate::i18n::msg("err.downloads.already_finished"));
        }
        picked.sort_unstable();
        picked.dedup();
        if picked.is_empty() || picked.iter().any(|i| *i >= item.torrent_files.len()) {
            bail!("{}", crate::i18n::msg("err.downloads.pick_at_least_one_file"));
        }
        let was_paused = item.status == Status::Paused;
        self.pause(id)?;
        self.update(id, |i| {
            i.only_files = (picked.len() < i.torrent_files.len()).then_some(picked);
            i.ask_files = false;
            // The total was of the other choice.
            i.total_bytes = None;
            i.status = Status::Paused;
        });
        if was_paused {
            self.save_and_emit();
            return Ok(());
        }
        self.resume(id)
    }

    /// Splits the speed limit between the two engines, by what is running in each.
    fn apply_limit(&self) {
        let (limit, torrents, direct) = {
            let st = self.state();
            let torrents = st.saved.items.iter().filter(|i| st.running.contains_key(&i.id) && i.kind == LinkKind::Torrent).count() as u64;
            (st.saved.settings.limit_kbps as u64 * 1024, torrents, (st.running.len() as u64).saturating_sub(torrents))
        };
        let share = |n: u64| if limit == 0 { 0 } else { (limit * n.max(1) / (torrents + direct).max(1)).min(limit) };
        self.engine.set_limit(share(torrents).min(u32::MAX as u64) as u32);
        self.net.throttle.set(share(direct));
    }

    /// Takes a download off the list. An unfinished one loses what it had downloaded;
    /// a finished one keeps its files.
    pub async fn remove(self: &Arc<Self>, id: &str) -> Result<()> {
        let running = {
            let mut st = self.state();
            let item = st
                .saved
                .items
                .iter()
                .find(|i| i.id == id)
                .ok_or_else(|| anyhow!(crate::i18n::msg("err.downloads.not_in_list")))?;
            if item.status == Status::Extracting {
                bail!("{}", crate::i18n::msg("err.downloads.wait_extraction"));
            }
            if !st.removing.iter().any(|r| r == id) {
                st.removing.push(id.to_string());
            }
            st.running.get(id).map(|r| r.stop.clone())
        };
        match running {
            // Its task deletes it when it ends.
            Some(stop) => stop.cancel(),
            None => self.delete(id).await,
        }
        self.emit();
        Ok(())
    }

    async fn delete(&self, id: &str) {
        let Ok(item) = self.item(id) else { return };
        if let Some(hash) = item.torrent_hash.as_deref().filter(|_| item.status != Status::Completed) {
            self.engine.forget(hash).await;
        }
        {
            let mut st = self.state();
            st.saved.items.retain(|i| i.id != id);
            st.removing.retain(|r| r != id);
        }
        self.save();
        if item.status != Status::Completed {
            let folder = item.working_folder();
            let _ = tokio::task::spawn_blocking(move || {
                // Windows can still hold a file for a moment.
                for wait in [0, 300, 1000, 3000] {
                    std::thread::sleep(Duration::from_millis(wait));
                    if !folder.exists() || std::fs::remove_dir_all(&folder).is_ok() {
                        break;
                    }
                }
            })
            .await;
        }
    }

    /// Starts what fits, in the order of the list.
    pub fn schedule(self: &Arc<Self>) {
        let started: Vec<(String, CancellationToken, Arc<Live>)> = {
            let mut st = self.state();
            let slots = st.saved.settings.max_active.saturating_sub(st.running.len());
            // A paused download still closing its files is in `running`: it waits for that.
            let ids: Vec<String> = st
                .saved
                .items
                .iter()
                .filter(|i| i.status == Status::Queued && !st.running.contains_key(&i.id) && !st.removing.contains(&i.id))
                .take(slots)
                .map(|i| i.id.clone())
                .collect();
            ids.into_iter()
                .map(|id| {
                    let running = Running { stop: CancellationToken::new(), live: Arc::default() };
                    let out = (id.clone(), running.stop.clone(), running.live.clone());
                    if let Some(i) = st.saved.items.iter_mut().find(|i| i.id == id) {
                        i.status = Status::Downloading;
                    }
                    st.running.insert(id, running);
                    out
                })
                .collect()
        };
        self.apply_limit();
        for (id, stop, live) in started {
            let this = self.clone();
            self.runtime.spawn(async move { this.run(id, stop, live).await });
        }
        self.emit();
    }

    async fn run(self: Arc<Self>, id: String, stop: CancellationToken, live: Arc<Live>) {
        let result = {
            let work = self.transfer(&id, &stop, &live);
            tokio::pin!(work);
            let mut tick = tokio::time::interval(Duration::from_secs(1));
            let (mut last, mut at, mut saved_at) = (None::<u64>, Instant::now(), Instant::now());
            let direct = self.item(&id).is_ok_and(|i| i.kind != LinkKind::Torrent);
            loop {
                tokio::select! {
                    r = &mut work => break r,
                    _ = tick.tick() => {
                        let done = live.done.load(Relaxed);
                        if direct {
                            let secs = at.elapsed().as_secs_f64().max(0.001);
                            let now = last.map_or(0.0, |l| done.saturating_sub(l) as f64 / secs);
                            let before = live.speed.load(Relaxed) as f64;
                            live.speed.store(if before > 0.0 { before * 0.7 + now * 0.3 } else { now } as u64, Relaxed);
                        }
                        (last, at) = (Some(done).filter(|d| *d > 0), Instant::now());
                        if saved_at.elapsed() > SAVE_EVERY {
                            saved_at = Instant::now();
                            self.keep_progress(&id, &live);
                            self.save();
                        }
                        self.emit();
                    }
                }
            }
        };
        self.keep_progress(&id, &live);
        let removed = {
            let mut st = self.state();
            if st.removing.contains(&id) {
                true
            } else {
                if let Some(i) = st.saved.items.iter_mut().find(|i| i.id == id) {
                    match &result {
                        Ok(folder) => {
                            i.status = Status::Completed;
                            i.folder = Some(folder.clone());
                            i.finished_at = Some(now());
                            i.total_bytes = i.total_bytes.or(Some(i.done_bytes));
                            i.done_bytes = i.total_bytes.unwrap_or(i.done_bytes);
                            i.error = None;
                        }
                        Err(e) if e.is::<NeedsChoice>() => {
                            if i.status == Status::Downloading {
                                i.status = Status::Choosing;
                            }
                        }
                        // Paused, or already queued again by a quick "resume".
                        Err(e) if e.is::<Stopped>() => {
                            if i.status == Status::Downloading {
                                i.status = Status::Paused;
                            }
                        }
                        Err(e) => {
                            i.status = Status::Failed;
                            i.error = Some(e.to_string());
                            if e.is::<IsPage>() {
                                i.page_url = i.parts.iter().find(|p| !p.done).map(|p| p.uri.clone());
                            }
                        }
                    }
                }
                st.running.remove(&id);
                false
            }
        };
        if removed {
            if let Ok(folder) = &result {
                // Cancelled at the very end: the folder was just renamed by this task.
                let _ = std::fs::remove_dir_all(folder);
            }
            self.delete(&id).await;
            self.state().running.remove(&id);
        }
        self.save_and_emit();
        self.schedule();
    }

    fn keep_progress(&self, id: &str, live: &Live) {
        let (done, total) = (live.done.load(Relaxed), live.total.load(Relaxed));
        self.update(id, |i| {
            if done > 0 {
                i.done_bytes = done;
            }
            if total > 0 {
                i.total_bytes = Some(total);
            }
        });
    }

    async fn transfer(&self, id: &str, stop: &CancellationToken, live: &Live) -> Result<PathBuf> {
        let mut item = self.item(id)?;
        let work = item.working_folder();
        if item.complete && !work.exists() {
            if let Some(dest) = item.folder.as_ref().filter(|p| p.is_dir()) {
                return Ok(dest.clone());
            }
            // Neither working nor final folder exists anymore: start fresh.
            self.update(id, |i| {
                i.complete = false;
                i.folder = None;
                for p in &mut i.parts {
                    p.done = false;
                    p.tag = None;
                }
            });
            self.save();
            item = self.item(id)?;
        }
        if !item.complete {
            std::fs::create_dir_all(&work).context(crate::i18n::msg("err.downloads.folder_create_failed"))?;
            if item.kind == LinkKind::Torrent {
                live.checking.store(true, Relaxed);
                let known: Vec<String> = self.state().saved.items.iter().filter(|i| i.status != Status::Completed).filter_map(|i| i.torrent_hash.clone()).collect();
                let uri = &item
                    .parts
                    .first()
                    .ok_or_else(|| anyhow!(crate::i18n::msg("err.downloads.no_link")))?
                    .uri;
                let host = TorrentHost { manager: self, id, live, ask: item.ask_files, only: item.only_files.clone() };
                self.engine
                    .download(&self.net, uri, &work, &known, item.torrent_hash.as_deref(), item.only_files.as_deref(), &host, stop)
                    .await?;
                self.drop_unpicked(id, &work);
            } else {
                let mut parts = item.parts.clone();
                http::download(&self.net, &work, &mut parts, &Reporter { manager: self, id, live }, stop).await?;
            }
            let planned = files::free_folder(&item.parent, &item.title);
            self.update(id, |i| {
                i.complete = true;
                i.folder = Some(planned.clone());
            });
            self.save();
            item.folder = Some(planned);
        }
        let (parent, title, preferred) = (item.parent.clone(), item.title.clone(), item.folder.clone());
        tokio::task::spawn_blocking(move || finish(&work, &parent, &title, preferred)).await?
    }

    /// Pieces of a torrent cross files, so bits of the files left out are on disk too.
    fn drop_unpicked(&self, id: &str, work: &Path) {
        let Ok(item) = self.item(id) else { return };
        let Some(only) = item.only_files else { return };
        for (_, file) in item.torrent_files.iter().enumerate().filter(|(i, _)| !only.contains(i)) {
            if let Some(path) = files::safe_relative(file.path.split('/')) {
                let _ = std::fs::remove_file(work.join(&path));
                // Only succeeds on empty folders.
                for parent in path.ancestors().skip(1).filter(|p| !p.as_os_str().is_empty()) {
                    let _ = std::fs::remove_dir(work.join(parent));
                }
            }
        }
    }

    fn finished_folder(&self, id: &str) -> Result<PathBuf> {
        let item = self.item(id)?;
        let folder = item
            .folder
            .filter(|_| item.status == Status::Completed)
            .ok_or_else(|| anyhow!(crate::i18n::msg("err.downloads.not_finished")))?;
        if !folder.is_dir() {
            bail!("{}", crate::i18n::msg("err.downloads.folder_missing"));
        }
        Ok(folder)
    }

    pub fn folder(&self, id: &str) -> Result<PathBuf> {
        self.finished_folder(id)
    }

    /// Confirms that a download exists and reached `Completed`, even if the user later
    /// deleted the original installer/download folder after installing the game elsewhere.
    pub fn require_completed(&self, id: &str) -> Result<()> {
        let item = self.item(id)?;
        if item.status != Status::Completed {
            bail!("{}", crate::i18n::msg("err.downloads.not_finished"));
        }
        Ok(())
    }

    pub fn files(&self, id: &str, suggest: impl FnOnce(&Path) -> Option<PathBuf>) -> Result<FoundFiles> {
        let folder = self.finished_folder(id)?;
        let unfinished = self.item(id)?.unfinished;
        if let Some(u) = &unfinished {
            // If the launcher closed mid-HatchZip extraction, protect partial output before listing programs.
            extract::protect_output(&u.output);
        }
        let suggested = suggest(&folder);
        let mut found = files::list_files(&folder, suggested.as_deref());
        found.unfinished = unfinished.map(|u| u.archive);
        Ok(found)
    }

    /// A program of the download, checked to be inside its folder.
    pub fn program(&self, id: &str, relative: &str) -> Result<PathBuf> {
        let path = files::resolve_inside(&self.finished_folder(id)?, relative)?;
        let ext = path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
        if ext != "exe" && ext != "msi" {
            bail!("{}", crate::i18n::msg("err.downloads.pick_program_only"));
        }
        Ok(path)
    }

    pub fn set_library_game(&self, id: &str, game_id: &str) {
        self.update(id, |i| i.library_game_id = Some(game_id.to_string()));
        self.save_and_emit();
    }

    /// Extracts an archive of a finished download. `seven_zip` is the installed program.
    pub async fn extract(self: &Arc<Self>, id: &str, relative: &str, method: Method, seven_zip: Option<PathBuf>) -> Result<()> {
        let percent = Percent::default();
        let (folder, item) = {
            let mut guard = self.state();
            let st = &mut *guard;
            let item = st
                .saved
                .items
                .iter_mut()
                .find(|i| i.id == id)
                .ok_or_else(|| anyhow!(crate::i18n::msg("err.downloads.not_in_list")))?;
            if item.status == Status::Extracting {
                bail!("{}", crate::i18n::msg("err.downloads.already_extracting"));
            }
            let folder = item
                .folder
                .clone()
                .filter(|_| item.status == Status::Completed)
                .ok_or_else(|| anyhow!(crate::i18n::msg("err.downloads.not_finished")))?;
            if !folder.is_dir() {
                bail!("{}", crate::i18n::msg("err.downloads.folder_missing"));
            }
            if method == Method::HatchZip && item.unfinished.as_ref().is_some_and(|u| u.archive != relative) {
                bail!("{}", crate::i18n::msg("err.downloads.finish_hatchzip_first"));
            }
            item.status = Status::Extracting;
            st.extracting.insert(id.to_string(), percent.clone());
            (folder, item.clone())
        };
        let resume = item.unfinished.clone().filter(|u| u.archive == relative);
        let archive = match (&resume, files::resolve_inside(&folder, relative)) {
            (Some(_), _) if method != Method::HatchZip => {
                Err(anyhow!(crate::i18n::msg("err.downloads.continue_with_hatchzip")))
            }
            (_, Ok(path)) => Ok(path),
            // HatchZip may have used up the archive just before the launcher closed.
            (Some(_), Err(_)) => files::safe_relative(relative.split(['/', '\\']))
                .map(|r| folder.join(r))
                .ok_or_else(|| anyhow!(crate::i18n::msg("err.downloads.invalid_file"))),
            (None, Err(e)) => Err(e),
        };
        let archive = match archive {
            Ok(a) => a,
            Err(e) => {
                self.state().extracting.remove(id);
                self.update(id, |i| i.status = Status::Completed);
                return Err(e);
            }
        };
        self.emit();

        let (this, own, name, shown) = (self.clone(), id.to_string(), relative.to_string(), percent.clone());
        let work = tokio::task::spawn_blocking(move || {
            let password = item.password.as_deref();
            match method {
                Method::Simple => files::extract_zip(&archive, password, &|done, all| shown.store(done * 100 / all.max(1), Relaxed)),
                Method::SevenZip => {
                    let program = seven_zip
                        .ok_or_else(|| anyhow!(crate::i18n::msg("err.downloads.seven_zip_missing")))?;
                    extract::seven_zip(&program, &archive, password, &shown)
                }
                Method::HatchZip => {
                    let started = |output: &Path| {
                        this.update(&own, |i| i.unfinished = Some(Unfinished { archive: name.clone(), output: output.to_path_buf() }));
                        this.save();
                    };
                    let result = extract::hatch(&archive, password, resume.as_ref().map(|r| r.output.as_path()), &shown, &started);
                    if result.is_ok() || !extract::can_continue(&archive) {
                        this.update(&own, |i| {
                            if i.unfinished.as_ref().is_some_and(|u| u.archive == name) {
                                i.unfinished = None;
                            }
                        });
                    }
                    result
                }
            }
        });
        tokio::pin!(work);
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        let result = loop {
            tokio::select! {
                r = &mut work => break r,
                _ = tick.tick() => self.emit(),
            }
        };
        self.state().extracting.remove(id);
        self.update(id, |i| i.status = Status::Completed);
        self.save_and_emit();
        result?.map(|_| ())
    }
}

struct TorrentHost<'a> {
    manager: &'a Manager,
    id: &'a str,
    live: &'a Live,
    ask: bool,
    only: Option<Vec<usize>>,
}

impl torrent::Host for TorrentHost<'_> {
    fn hash(&self, hash: &str) -> bool {
        let mut st = self.manager.state();
        if st.saved.items.iter().any(|i| i.id != self.id && i.status != Status::Completed && i.torrent_hash.as_deref() == Some(hash)) {
            return false;
        }
        if let Some(i) = st.saved.items.iter_mut().find(|i| i.id == self.id) {
            i.torrent_hash = Some(hash.to_string());
        }
        true
    }

    fn files(&self, files: Vec<TorrentFile>) -> Result<Option<Vec<usize>>> {
        let count = files.len();
        if count <= MAX_LISTED_FILES {
            self.manager.update(self.id, |i| i.torrent_files = files);
        }
        self.manager.save();
        if self.ask && count > MAX_LISTED_FILES {
            self.manager.update(self.id, |i| i.ask_files = false);
            self.manager.save();
            bail!(Fatal(crate::i18n::msg("err.downloads.torrent_too_many_files")));
        }
        if self.ask && count > 1 {
            bail!(NeedsChoice);
        }
        Ok(self.only.clone().filter(|o| o.iter().all(|i| *i < count)))
    }

    fn live(&self, l: torrent::Live) {
        self.live.checking.store(l.checking, Relaxed);
        self.live.done.store(l.done, Relaxed);
        self.live.total.store(l.total, Relaxed);
        self.live.speed.store(l.speed, Relaxed);
        self.live.peers.store(l.peers as u64, Relaxed);
    }
}

/// Renames the working folder to the game's name.
fn finish(work: &Path, parent: &Path, title: &str, preferred: Option<PathBuf>) -> Result<PathBuf> {
    files::mark_from_internet(work);
    let mut last = None;
    // An antivirus reading the new files makes the rename fail for a few seconds.
    for wait in [0u64, 500, 1500, 4000, 8000] {
        std::thread::sleep(Duration::from_millis(wait));
        let target = preferred
            .as_ref()
            .filter(|p| !p.exists())
            .cloned()
            .unwrap_or_else(|| files::free_folder(parent, title));
        match std::fs::rename(work, &target) {
            Ok(()) => return Ok(target),
            Err(e) => last = Some(e),
        }
    }
    if let Some(e) = last {
        return Err(anyhow!(e).context(crate::i18n::msg("err.downloads.windows_locked_folder")));
    }
    bail!("{}", crate::i18n::msg("err.downloads.windows_locked_folder"))
}

struct Reporter<'a> {
    manager: &'a Manager,
    id: &'a str,
    live: &'a Live,
}

impl Progress for Reporter<'_> {
    fn parts(&self, parts: &[Part]) {
        self.manager.update(self.id, |i| i.parts = parts.to_vec());
        self.manager.save();
    }
    fn bytes(&self, done: u64, total: Option<u64>) {
        self.live.done.store(done, Relaxed);
        self.live.total.store(total.unwrap_or(0), Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Bench {
        dir: PathBuf,
        saved: Arc<Mutex<Saved>>,
        manager: Arc<Manager>,
    }

    fn open(dir: &Path, saved: Saved) -> Bench {
        let keep = Arc::new(Mutex::new(saved.clone()));
        let k = keep.clone();
        let hooks = Hooks { save: Box::new(move |s| *k.lock().unwrap() = s.clone()), changed: Box::new(|_| {}) };
        let manager = Manager::new(saved, dir, Net::for_tests(), hooks, tokio::runtime::Handle::current());
        Bench { dir: dir.to_path_buf(), saved: keep, manager }
    }

    fn bench() -> Bench {
        let dir = std::env::temp_dir().join(format!("friendo-queue-{}", uuid::Uuid::new_v4()));
        open(&dir, Saved { settings: Settings { folder: dir.join("jogos"), max_active: 1, limit_kbps: 0 }, items: vec![] })
    }

    fn new(title: &str, uris: &[String]) -> NewDownload {
        NewDownload { title: title.into(), game_id: None, source_name: "Teste".into(), mirror: Mirror { uris: uris.to_vec() }, password: None, ask_files: false }
    }

    impl Bench {
        async fn until(&self, id: &str, status: Status) -> ItemView {
            for _ in 0..200 {
                let found = self.manager.snapshot().items.into_iter().find(|i| i.id == id);
                if let Some(i) = found.filter(|i| i.status == status) {
                    return i;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            panic!("{id} never became {status:?}: {:?}", self.manager.snapshot().items);
        }
    }

    #[tokio::test]
    async fn runs_in_order_finishes_in_a_clean_folder_and_lists_the_files() {
        let base = http::tests::server(vec![5; 40_000], Arc::default()).await;
        let b = bench();
        let a = b.manager.add(new("Jogo: Um", &[format!("{base}/a")]), LinkKind::Direct).unwrap();
        let c = b.manager.add(new("Jogo: Um", &[format!("{base}/c")]), LinkKind::Direct).unwrap();
        assert!(b.manager.add(new("De novo", &[format!("{base}/c")]), LinkKind::Direct).is_err(), "same link twice");
        assert_eq!(b.manager.snapshot().items[1].status, Status::Queued, "one at a time");
        let first = b.until(&a, Status::Completed).await;
        let second = b.until(&c, Status::Completed).await;
        assert_eq!(first.folder.unwrap(), b.dir.join("jogos").join("Jogo Um").to_string_lossy());
        assert!(second.folder.unwrap().ends_with("Jogo Um (2)"));
        assert_eq!((first.done_bytes, first.total_bytes), (40_000, Some(40_000)));
        assert_eq!(b.manager.files(&a, |_| None).unwrap().archives.len(), 1);
        assert!(b.manager.program(&a, "Meu Jogo.zip").is_err(), "only programs");
        // A finished download leaves the list and keeps its files.
        b.manager.remove(&a).await.unwrap();
        assert!(b.dir.join("jogos/Jogo Um/Meu Jogo.zip").is_file());
        assert_eq!(b.saved.lock().unwrap().items.len(), 1);
        std::fs::remove_dir_all(&b.dir).unwrap();
    }

    #[tokio::test]
    async fn pause_continues_after_a_restart_and_cancel_leaves_nothing() {
        // Sends slowly, so there is time to pause.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        const SIZE: usize = 400_000;
        tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            loop {
                let Ok((mut s, _)) = listener.accept().await else { return };
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let n = s.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase();
                    let from = req.lines().find_map(|l| l.strip_prefix("range: bytes=")).and_then(|r| r.trim_end_matches('-').parse::<usize>().ok());
                    let at = from.unwrap_or(0);
                    let status = if from.is_some() { format!("206 Partial Content\r\ncontent-range: bytes {at}-{}/{SIZE}", SIZE - 1) } else { "200 OK".into() };
                    let _ = s.write_all(format!("HTTP/1.1 {status}\r\netag: \"a\"\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", SIZE - at).as_bytes()).await;
                    for chunk in (at..SIZE).collect::<Vec<_>>().chunks(20_000) {
                        let data: Vec<u8> = chunk.iter().map(|n| (n % 251) as u8).collect();
                        if s.write_all(&data).await.is_err() {
                            return;
                        }
                        tokio::time::sleep(Duration::from_millis(40)).await;
                    }
                });
            }
        });

        let b = bench();
        let id = b.manager.add(new("Lento", &[format!("{base}/jogo.bin")]), LinkKind::Direct).unwrap();
        let work = b.dir.join("jogos").join(format!(".friendo-{id}"));
        for _ in 0..100 {
            if work.join("jogo.bin").metadata().is_ok_and(|m| m.len() > 60_000) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        b.manager.pause(&id).unwrap();
        for _ in 0..100 {
            if b.manager.state().running.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let half = work.join("jogo.bin").metadata().unwrap().len();
        assert!(half > 0 && half < SIZE as u64, "{half}");
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert_eq!(work.join("jogo.bin").metadata().unwrap().len(), half, "paused means stopped");

        // Another run of the launcher, from what was saved.
        let saved = b.saved.lock().unwrap().clone();
        assert_eq!(saved.items[0].status, Status::Paused);
        let again = open(&b.dir, saved);
        again.manager.schedule();
        assert_eq!(again.manager.snapshot().items[0].status, Status::Paused, "a paused download waits for the user");
        again.manager.resume(&id).unwrap();
        again.until(&id, Status::Completed).await;
        let expected: Vec<u8> = (0..SIZE).map(|n| (n % 251) as u8).collect();
        assert_eq!(std::fs::read(b.dir.join("jogos/Lento/jogo.bin")).unwrap(), expected);

        let gone = again.manager.add(new("Cancelado", &[format!("{base}/outro.bin")]), LinkKind::Direct).unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
        again.manager.remove(&gone).await.unwrap();
        assert!(again.manager.snapshot().items.iter().all(|i| i.id != gone), "leaves the list at once");
        for _ in 0..100 {
            if again.saved.lock().unwrap().items.len() == 1 && !b.dir.join("jogos").join(format!(".friendo-{gone}")).exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let left: Vec<_> = std::fs::read_dir(b.dir.join("jogos")).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left, ["Lento"], "cancelling deletes only its own folder");
        std::fs::remove_dir_all(&b.dir).unwrap();
    }

    #[tokio::test]
    async fn extracts_what_was_downloaded_and_keeps_the_download_usable() {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        std::io::Write::write_all(
            {
                zip.start_file("Nave/nave.exe", zip::write::SimpleFileOptions::default()).unwrap();
                &mut zip
            },
            b"MZ",
        )
        .unwrap();
        let base = http::tests::server(zip.finish().unwrap().into_inner(), Arc::default()).await;
        let b = bench();
        let id = b.manager.add(new("Nave", &[format!("{base}/a")]), LinkKind::Direct).unwrap();
        b.until(&id, Status::Completed).await;
        let missing = b.manager.extract(&id, "Meu Jogo.zip", Method::SevenZip, None).await;
        assert!(missing.unwrap_err().to_string().contains("err.downloads.seven_zip_missing"));
        assert_eq!(b.until(&id, Status::Completed).await.extract_percent, None);
        assert!(b.manager.extract(&id, "../x.zip", Method::HatchZip, None).await.is_err());
        b.manager.extract(&id, "Meu Jogo.zip", Method::Simple, None).await.unwrap();
        b.manager.extract(&id, "Meu Jogo.zip", Method::HatchZip, None).await.unwrap();
        let found = b.manager.files(&id, |_| None).unwrap();
        assert_eq!((found.archives.len(), found.programs.len(), found.unfinished), (0, 2, None));
        assert!(b.saved.lock().unwrap().items[0].unfinished.is_none());
        std::fs::remove_dir_all(&b.dir).unwrap();
    }

    #[test]
    fn a_list_saved_by_the_first_version_still_opens() {
        let old = r#"{"settings":{"folder":"D:/Jogos","maxActive":2},"items":[{"id":"a","title":"T","gameId":null,"sourceName":"F","kind":"direct","label":"x","password":null,"status":"paused","error":null,"pageUrl":null,"parent":"D:/Jogos","folder":null,"parts":[],"torrentHash":null,"complete":false,"doneBytes":0,"totalBytes":null,"createdAt":1,"finishedAt":null,"libraryGameId":null}]}"#;
        let saved: Saved = serde_json::from_str(old).unwrap();
        assert_eq!((saved.items.len(), saved.settings.max_active, saved.settings.limit_kbps), (1, 2, 0));
    }

    #[tokio::test]
    async fn a_page_fails_with_its_address_and_page_hosts_are_not_started() {
        let base = http::tests::server(vec![1], Arc::default()).await;
        let b = bench();
        let id = b.manager.add(new("Página", &[format!("{base}/pagina")]), LinkKind::Direct).unwrap();
        let failed = b.until(&id, Status::Failed).await;
        assert_eq!(failed.page_url, Some(format!("{base}/pagina")));
        assert!(b.manager.start(new("X", &["https://gofile.io/d/abc".into()])).is_err());
        assert!(b.manager.start(new("X", &["http://127.0.0.1/a.zip".into()])).is_err());
        assert!(b.manager.start(new("X", &[])).is_err());
        assert!(b.manager.set_settings("relativa", 1, 0).is_err());
        std::fs::remove_dir_all(&b.dir).unwrap();
    }

    #[tokio::test]
    async fn guards_choose_files_after_complete_and_preserves_unfinished_hatch() {
        use super::torrent::Host as _;
        let b = bench();
        let dir = b.dir.join("jogos/Teste");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.zip"), b"x").unwrap();
        std::fs::write(dir.join("b.zip"), b"y").unwrap();
        let id = "item-guard".to_string();
        {
            let mut st = b.manager.state();
            st.saved.items.push(Item {
                id: id.clone(),
                title: "Teste".into(),
                status: Status::Failed,
                complete: true,
                parent: b.dir.join("jogos"),
                folder: Some(dir.clone()),
                torrent_files: vec![TorrentFile { path: "a.zip".into(), size: 1 }, TorrentFile { path: "b.zip".into(), size: 1 }],
                ask_files: true,
                unfinished: Some(Unfinished { archive: "a.zip".into(), output: dir.join("a") }),
                ..Default::default()
            });
        }
        // choose_files refuses when complete == true even if status == Failed (rename failed).
        assert!(b.manager.choose_files(&id, vec![0]).await.is_err());

        // HatchZip refuses extracting b.zip while a.zip is unfinished and keeps a.zip's record.
        b.manager.update(&id, |i| i.status = Status::Completed);
        let err = b.manager.extract(&id, "b.zip", Method::HatchZip, None).await.unwrap_err();
        assert!(err.to_string().contains("err.downloads.finish_hatchzip_first"), "{err}");
        assert_eq!(b.manager.item(&id).unwrap().unfinished.as_ref().map(|u| u.archive.as_str()), Some("a.zip"));

        // Over-limit torrent disables ask_files so retrying downloads everything.
        let live = Live::default();
        let host = TorrentHost { manager: &b.manager, id: &id, live: &live, ask: true, only: None };
        let huge: Vec<TorrentFile> = (0..=MAX_LISTED_FILES).map(|n| TorrentFile { path: format!("f{n}.bin"), size: 1 }).collect();
        assert!(host.files(huge).is_err());
        assert!(!b.manager.item(&id).unwrap().ask_files);
        std::fs::remove_dir_all(&b.dir).unwrap();
    }
}
