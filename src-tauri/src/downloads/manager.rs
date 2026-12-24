//! The download queue: what runs, what waits, what was paused, and what survives a restart.
//!
//! Every download has its own working folder (`.friendo-<id>`) inside the folder the user
//! chose, renamed to the game's name when it ends. So an unfinished game never looks
//! installed, and cancelling only ever deletes a folder this module created.
use super::files::{self, FoundFiles};
use super::http::{self, IsPage, Part, Progress, Stopped};
use super::link::{self, LinkKind};
use super::net::Net;
use super::source::Mirror;
use super::torrent::{self, Engine};
use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

pub const MAX_ACTIVE: usize = 3;
const SAVE_EVERY: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    #[default]
    Queued,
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
}

impl Default for Settings {
    fn default() -> Self {
        let base = dirs::download_dir().or_else(dirs::home_dir).unwrap_or_else(std::env::temp_dir);
        Self { folder: base.join("Friendo Launcher"), max_active: 1 }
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
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub items: Vec<ItemView>,
    pub folder: String,
    pub max_active: usize,
    pub free_bytes: Option<u64>,
}

pub struct NewDownload {
    pub title: String,
    pub game_id: Option<String>,
    pub source_name: String,
    pub mirror: Mirror,
    pub password: Option<String>,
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
            state: Mutex::new(State { saved, running: HashMap::new(), removing: vec![] }),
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
                }
            })
            .collect();
        Snapshot {
            items,
            folder: st.saved.settings.folder.to_string_lossy().into_owned(),
            max_active: st.saved.settings.max_active,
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
        self.state().saved.items.iter().find(|i| i.id == id).cloned().ok_or_else(|| anyhow!("este download saiu da lista"))
    }

    pub fn set_settings(self: &Arc<Self>, folder: &str, max_active: usize) -> Result<()> {
        let folder = PathBuf::from(folder.trim());
        if !folder.is_absolute() {
            bail!("escolha uma pasta deste PC");
        }
        std::fs::create_dir_all(&folder).context("não deu para usar esta pasta")?;
        self.state().saved.settings = Settings { folder, max_active: max_active.clamp(1, MAX_ACTIVE) };
        self.save_and_emit();
        self.schedule();
        Ok(())
    }

    pub fn start(self: &Arc<Self>, new: NewDownload) -> Result<String> {
        let first = new.mirror.uris.first().ok_or_else(|| anyhow!("este download não tem link"))?;
        let kind = link::classify(first).ok_or_else(|| anyhow!("link não permitido"))?;
        if kind == LinkKind::Page {
            bail!("este link abre no navegador");
        }
        self.add(new, kind)
    }

    fn add(self: &Arc<Self>, new: NewDownload, kind: LinkKind) -> Result<String> {
        let id = uuid::Uuid::new_v4().simple().to_string();
        {
            let mut st = self.state();
            let same = |i: &Item| i.status != Status::Completed && i.parts.iter().map(|p| &p.uri).eq(new.mirror.uris.iter());
            if st.saved.items.iter().any(same) {
                bail!("este download já está na lista");
            }
            let parent = st.saved.settings.folder.clone();
            std::fs::create_dir_all(&parent).context("não deu para criar a pasta de downloads")?;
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
        .ok_or_else(|| anyhow!("este download saiu da lista"))?;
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
        .ok_or_else(|| anyhow!("este download saiu da lista"))?;
        self.save_and_emit();
        self.schedule();
        Ok(())
    }

    /// Takes a download off the list. An unfinished one loses what it had downloaded;
    /// a finished one keeps its files.
    pub async fn remove(self: &Arc<Self>, id: &str) -> Result<()> {
        let running = {
            let mut st = self.state();
            let item = st.saved.items.iter().find(|i| i.id == id).ok_or_else(|| anyhow!("este download saiu da lista"))?;
            if item.status == Status::Extracting {
                bail!("espere a extração terminar");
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
            std::fs::create_dir_all(&work).context("não deu para criar a pasta do download")?;
            if item.kind == LinkKind::Torrent {
                live.checking.store(true, Relaxed);
                let known: Vec<String> = self.state().saved.items.iter().filter(|i| i.status != Status::Completed).filter_map(|i| i.torrent_hash.clone()).collect();
                let on_hash = |hash: &str| {
                    let mut st = self.state();
                    if st.saved.items.iter().any(|i| i.id != id && i.status != Status::Completed && i.torrent_hash.as_deref() == Some(hash)) {
                        return false;
                    }
                    if let Some(i) = st.saved.items.iter_mut().find(|i| i.id == id) {
                        i.torrent_hash = Some(hash.to_string());
                    }
                    true
                };
                let on_live = |l: torrent::Live| {
                    live.checking.store(l.checking, Relaxed);
                    live.done.store(l.done, Relaxed);
                    live.total.store(l.total, Relaxed);
                    live.speed.store(l.speed, Relaxed);
                    live.peers.store(l.peers as u64, Relaxed);
                };
                let uri = &item.parts.first().ok_or_else(|| anyhow!("este download não tem link"))?.uri;
                self.engine.download(&self.net, uri, &work, &known, &on_hash, &on_live, stop).await?;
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

    fn finished_folder(&self, id: &str) -> Result<PathBuf> {
        let item = self.item(id)?;
        let folder = item.folder.filter(|_| item.status == Status::Completed).ok_or_else(|| anyhow!("este download ainda não terminou"))?;
        if !folder.is_dir() {
            bail!("a pasta deste download não existe mais");
        }
        Ok(folder)
    }

    pub fn folder(&self, id: &str) -> Result<PathBuf> {
        self.finished_folder(id)
    }

    pub fn files(&self, id: &str, suggest: impl FnOnce(&Path) -> Option<PathBuf>) -> Result<FoundFiles> {
        let folder = self.finished_folder(id)?;
        let suggested = suggest(&folder);
        Ok(files::list_files(&folder, suggested.as_deref()))
    }

    /// A program of the download, checked to be inside its folder.
    pub fn program(&self, id: &str, relative: &str) -> Result<PathBuf> {
        let path = files::resolve_inside(&self.finished_folder(id)?, relative)?;
        let ext = path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
        if ext != "exe" && ext != "msi" {
            bail!("escolha um programa (.exe ou .msi)");
        }
        Ok(path)
    }

    pub fn set_library_game(&self, id: &str, game_id: &str) {
        self.update(id, |i| i.library_game_id = Some(game_id.to_string()));
        self.save_and_emit();
    }

    pub async fn extract(self: &Arc<Self>, id: &str, relative: &str) -> Result<()> {
        let (folder, password) = {
            let mut st = self.state();
            let item = st.saved.items.iter_mut().find(|i| i.id == id).ok_or_else(|| anyhow!("este download saiu da lista"))?;
            if item.status == Status::Extracting {
                bail!("este download já está sendo extraído");
            }
            let folder = item.folder.clone().filter(|_| item.status == Status::Completed).ok_or_else(|| anyhow!("este download ainda não terminou"))?;
            if !folder.is_dir() {
                bail!("a pasta deste download não existe mais");
            }
            item.status = Status::Extracting;
            (folder, item.password.clone())
        };
        let zip = match files::resolve_inside(&folder, relative) {
            Ok(z) => z,
            Err(e) => {
                self.update(id, |i| i.status = Status::Completed);
                return Err(e);
            }
        };
        self.emit();
        let result = tokio::task::spawn_blocking(move || files::extract_zip(&zip, password.as_deref(), &|_, _| {})).await;
        self.update(id, |i| i.status = Status::Completed);
        self.save_and_emit();
        result?.map(|_| ())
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
    bail!("O download terminou, mas o Windows não liberou a pasta ({}). Tente de novo.", last.map(|e| e.to_string()).unwrap_or_default())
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
        open(&dir, Saved { settings: Settings { folder: dir.join("jogos"), max_active: 1 }, items: vec![] })
    }

    fn new(title: &str, uris: &[String]) -> NewDownload {
        NewDownload { title: title.into(), game_id: None, source_name: "Teste".into(), mirror: Mirror { uris: uris.to_vec() }, password: None }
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
        assert_eq!(b.manager.files(&a, |_| None).unwrap().zips.len(), 1);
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
    async fn a_page_fails_with_its_address_and_page_hosts_are_not_started() {
        let base = http::tests::server(vec![1], Arc::default()).await;
        let b = bench();
        let id = b.manager.add(new("Página", &[format!("{base}/pagina")]), LinkKind::Direct).unwrap();
        let failed = b.until(&id, Status::Failed).await;
        assert_eq!(failed.page_url, Some(format!("{base}/pagina")));
        assert!(b.manager.start(new("X", &["https://gofile.io/d/abc".into()])).is_err());
        assert!(b.manager.start(new("X", &["http://127.0.0.1/a.zip".into()])).is_err());
        assert!(b.manager.start(new("X", &[])).is_err());
        assert!(b.manager.set_settings("relativa", 1).is_err());
        std::fs::remove_dir_all(&b.dir).unwrap();
    }
}
