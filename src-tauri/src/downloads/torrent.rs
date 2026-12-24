//! Torrent engine (librqbit, Apache-2.0), started only when there is a torrent to download.
//! It makes outgoing connections only and stops sharing as soon as the download ends.
use super::files;
use super::http::{Fatal, Stopped};
use super::link;
use super::net::Net;
use anyhow::{anyhow, bail, Context, Result};
use librqbit::api::TorrentIdOrHash;
use librqbit::{AddTorrent, AddTorrentOptions, AddTorrentResponse, ManagedTorrent, Session, SessionOptions, SessionPersistenceConfig, TorrentStatsState};
use serde::{Deserialize, Serialize};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::OnceCell;
use tokio_util::sync::CancellationToken;

const FIND_TIMEOUT: Duration = Duration::from_secs(180);
const MAX_TORRENT_FILE: usize = 20 << 20;

pub struct Live {
    pub checking: bool,
    pub done: u64,
    pub total: u64,
    /// Bytes per second.
    pub speed: u64,
    pub peers: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TorrentFile {
    /// Relative path with `/`.
    pub path: String,
    pub size: u64,
}

/// The torrent stopped for the user to pick its files.
#[derive(Debug)]
pub struct NeedsChoice;
impl std::fmt::Display for NeedsChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Escolha os arquivos")
    }
}
impl std::error::Error for NeedsChoice {}

/// The download the engine works for.
pub trait Host: Send + Sync {
    /// The torrent's id. False when another download already has it.
    fn hash(&self, hash: &str) -> bool;
    /// What is inside, before anything is written. Answers which files to download
    /// (`None` is all), or [`NeedsChoice`].
    fn files(&self, files: Vec<TorrentFile>) -> Result<Option<Vec<usize>>>;
    fn live(&self, live: Live);
}

pub struct Engine {
    limit: AtomicU32,
    /// Where the engine keeps what each torrent already has, to continue without rereading it all.
    folder: PathBuf,
    session: OnceCell<Arc<Session>>,
}

impl Engine {
    pub fn new(folder: PathBuf) -> Self {
        Self { limit: AtomicU32::new(0), folder, session: OnceCell::new() }
    }

    /// `known` are the hashes of the downloads in the list; anything else the engine
    /// remembers is from a removed download.
    async fn session(&self, known: &[String]) -> Result<Arc<Session>> {
        self.session
            .get_or_try_init(|| async {
                // reqwest 0.13, inside the engine, asks for the process-wide provider.
                let _ = rustls::crypto::ring::default_provider().install_default();
                std::fs::create_dir_all(&self.folder)?;
                let options = SessionOptions {
                    dht: Some(librqbit::DhtSessionConfig { persistence: None, ..Default::default() }),
                    fastresume: true,
                    persistence: Some(SessionPersistenceConfig::Json { folder: Some(self.folder.clone()) }),
                    disable_local_service_discovery: true,
                    ..Default::default()
                };
                let session = Session::new_with_opts(self.folder.clone(), options).await.context("o motor de torrent não iniciou")?;
                session.ratelimits.set_download_bps(NonZeroU32::new(self.limit.load(Ordering::Relaxed)));
                let restored: Vec<_> = session.with_torrents(|all| all.map(|(id, t)| (id, t.clone())).collect());
                for (id, torrent) in restored {
                    if known.contains(&torrent.info_hash().as_string()) {
                        let _ = session.pause(&torrent).await;
                    } else {
                        let _ = session.delete(id.into(), false).await;
                    }
                }
                Ok(session)
            })
            .await
            .cloned()
    }

    /// Bytes per second; 0 is no limit.
    pub fn set_limit(&self, bytes_per_second: u32) {
        self.limit.store(bytes_per_second, Ordering::Relaxed);
        if let Some(session) = self.session.get() {
            session.ratelimits.set_download_bps(NonZeroU32::new(bytes_per_second));
        }
    }

    /// Downloads into `folder` until complete. `had` is the torrent's id from an earlier run
    /// and `only` the files picked then.
    #[allow(clippy::too_many_arguments)]
    pub async fn download(
        &self,
        net: &Net,
        uri: &str,
        folder: &Path,
        known: &[String],
        had: Option<&str>,
        only: Option<&[usize]>,
        host: &dyn Host,
        stop: &CancellationToken,
    ) -> Result<()> {
        let session = tokio::select! {
            _ = stop.cancelled() => bail!(Stopped),
            s = self.session(known) => s?,
        };
        let torrent = tokio::select! {
            _ = stop.cancelled() => bail!(Stopped),
            t = async {
                match self.remembered(&session, had, folder).await {
                    Some(t) => Ok(t),
                    None => self.open(&session, net, uri, folder, host).await,
                }
            } => t?,
        };
        if let Some(only) = only {
            session.update_only_files(&torrent, &only.iter().copied().collect()).await?;
        }
        if torrent.is_paused() {
            session.unpause(&torrent).await?;
        }
        let mut tick = tokio::time::interval(Duration::from_millis(500));
        loop {
            tokio::select! {
                _ = stop.cancelled() => {
                    let _ = session.pause(&torrent).await;
                    bail!(Stopped);
                }
                _ = tick.tick() => {}
            }
            let stats = torrent.stats();
            if let TorrentStatsState::Error = stats.state {
                let why = stats.error.unwrap_or_else(|| "erro no torrent".into());
                // Forget it: trying again opens the files from the start.
                let _ = session.delete(torrent.id().into(), false).await;
                bail!("o torrent parou: {why}");
            }
            let live = stats.live.as_ref();
            host.live(Live {
                checking: matches!(stats.state, TorrentStatsState::Initializing { .. }),
                done: stats.progress_bytes,
                total: stats.total_bytes,
                speed: live.map_or(0, |l| (l.download_speed.mbps * 1024.0 * 1024.0) as u64),
                peers: live.map_or(0, |l| l.snapshot.peer_stats.live as usize),
            });
            if stats.finished {
                // No sharing after the end, and the files are free to be moved.
                session.delete(torrent.id().into(), false).await?;
                return Ok(());
            }
        }
    }

    async fn open(&self, session: &Arc<Session>, net: &Net, uri: &str, folder: &Path, host: &dyn Host) -> Result<Arc<ManagedTorrent>> {
        let source = if link::is_magnet(uri) {
            AddTorrent::from_url(uri.to_string())
        } else {
            AddTorrent::from_bytes(net.get_limited(net.file_url(uri)?, MAX_TORRENT_FILE).await?)
        };
        // Only the list of files first: nothing touches the disk before it is checked.
        let list = AddTorrentOptions { list_only: true, ..Default::default() };
        let found = tokio::time::timeout(FIND_TIMEOUT, session.add_torrent(source, Some(list)))
            .await
            .map_err(|_| anyhow!("Ninguém está compartilhando este torrent agora."))?
            .map_err(|e| anyhow!("não deu para abrir o torrent: {e:#}"))?;
        let found = match found {
            AddTorrentResponse::ListOnly(found) => found,
            _ => bail!("o torrent não foi aberto"),
        };
        let hash = found.info_hash.as_string();
        if !host.hash(&hash) {
            bail!(Fatal("Este torrent já está na lista de downloads.".into()));
        }
        let mut inside = Vec::new();
        for file in found.info.iter_file_details() {
            let parts: Vec<_> = file.filename.iter_components().collect();
            if files::safe_relative(parts.iter().map(|p| p.as_ref())).is_none() {
                bail!(Fatal("O torrent tem um nome de arquivo que o Windows não aceita.".into()));
            }
            inside.push(TorrentFile { path: parts.join("/"), size: file.len });
        }
        let sizes: Vec<u64> = inside.iter().map(|f| f.size).collect();
        let only = host.files(inside)?;
        let total: u64 = match &only {
            Some(only) => only.iter().filter_map(|i| sizes.get(*i)).sum(),
            None => sizes.iter().sum(),
        };
        let dir = folder.to_path_buf();
        let (free, used) = tokio::task::spawn_blocking(move || (files::free_space(&dir), files::folder_size(&dir))).await?;
        if free.is_some_and(|free| free < total.saturating_sub(used)) {
            bail!(Fatal("Não há espaço no disco para este download.".into()));
        }
        let options = AddTorrentOptions {
            output_folder: Some(folder.to_string_lossy().into_owned()),
            // The folder is this download's own; what is there is what it already has.
            overwrite: true,
            only_files: only,
            initial_peers: Some(found.seen_peers),
            ..Default::default()
        };
        match session.add_torrent(AddTorrent::from_bytes(found.torrent_bytes), Some(options)).await? {
            AddTorrentResponse::Added(_, t) | AddTorrentResponse::AlreadyManaged(_, t) => Ok(t),
            AddTorrentResponse::ListOnly(_) => bail!("o torrent não foi aberto"),
        }
    }

    /// The engine still has it from before a pause or a restart: it continues even before
    /// finding anyone who shares it.
    async fn remembered(&self, session: &Arc<Session>, had: Option<&str>, folder: &Path) -> Option<Arc<ManagedTorrent>> {
        let torrent = session.get(TorrentIdOrHash::parse(had?).ok()?)?;
        if torrent.output_folder() == folder {
            return Some(torrent);
        }
        let _ = session.delete(torrent.id().into(), false).await;
        None
    }

    pub async fn forget(&self, hash: &str) {
        if let (Some(session), Ok(id)) = (self.session.get(), TorrentIdOrHash::parse(hash)) {
            let _ = session.delete(id, false).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use librqbit::{create_torrent, CreateTorrentOptions, ListenerOptions};
    use std::sync::atomic::AtomicU64;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[derive(Default)]
    struct Watcher {
        done: AtomicU64,
        taken: bool,
        /// `Some(None)` stops to ask.
        pick: Option<Option<&'static str>>,
    }
    impl Host for Watcher {
        fn hash(&self, _: &str) -> bool {
            !self.taken
        }
        fn files(&self, files: Vec<TorrentFile>) -> Result<Option<Vec<usize>>> {
            match self.pick {
                None => Ok(None),
                Some(None) => bail!(NeedsChoice),
                Some(Some(name)) => Ok(Some(vec![files.iter().position(|f| f.path == name).unwrap()])),
            }
        }
        fn live(&self, l: Live) {
            self.done.store(l.done, Ordering::Relaxed);
        }
    }

    /// A whole torrent between two engines on this machine: the `.torrent` and the tracker
    /// come from a small local server, no outside network.
    #[tokio::test(flavor = "multi_thread")]
    async fn downloads_a_torrent_and_stops_sharing_when_it_ends() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let dir = std::env::temp_dir().join(format!("friendo-bt-{}", uuid::Uuid::new_v4()));
        let origin = dir.join("origem/Nave Livre");
        std::fs::create_dir_all(origin.join("dados")).unwrap();
        let body: Vec<u8> = (0..700_000u32).map(|n| (n % 251) as u8).collect();
        std::fs::write(origin.join("nave.exe"), b"MZ").unwrap();
        std::fs::write(origin.join("dados/mapa.bin"), &body).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let options = CreateTorrentOptions { name: Some("Nave Livre"), trackers: vec![format!("{base}/announce")], ..Default::default() };
        let created = create_torrent(&origin, options, &librqbit::spawn_utils::BlockingSpawner::new(2)).await.unwrap();
        let bytes = created.as_bytes().unwrap();

        let seeder = Session::new_with_opts(
            dir.join("origem"),
            SessionOptions {
                dht: None,
                ipv4_only: true,
                listen: Some(ListenerOptions { listen_addr: "127.0.0.1:0".parse().unwrap(), ..Default::default() }),
                disable_local_service_discovery: true,
                disable_trackers: true,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let seed = AddTorrentOptions { overwrite: true, output_folder: Some(origin.to_string_lossy().into_owned()), ..Default::default() };
        let seeding = seeder.add_torrent(AddTorrent::from_bytes(bytes.clone()), Some(seed)).await.unwrap().into_handle().unwrap();
        seeding.wait_until_completed().await.unwrap();
        let port = seeder.listen_addr().unwrap().port();

        let file = bytes.to_vec();
        tokio::spawn(async move {
            loop {
                let Ok((mut s, _)) = listener.accept().await else { return };
                let mut buf = vec![0u8; 4096];
                let n = s.read(&mut buf).await.unwrap_or(0);
                let body = if buf[..n].starts_with(b"GET /announce") {
                    let mut b = b"d8:intervali5e5:peers6:\x7f\x00\x00\x01".to_vec();
                    b.extend(port.to_be_bytes());
                    b.push(b'e');
                    b
                } else {
                    file.clone()
                };
                let _ = s.write_all(format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len()).as_bytes()).await;
                let _ = s.write_all(&body).await;
            }
        });

        let engine = Engine::new(dir.join("motor"));
        let out = dir.join("saida");
        let (net, uri, stop) = (Net::for_tests(), format!("{base}/nave.torrent"), CancellationToken::new());
        let host = Watcher::default();
        let run = engine.download(&net, &uri, &out, &[], None, None, &host, &stop);
        tokio::time::timeout(Duration::from_secs(40), run).await.expect("in time").unwrap();
        assert_eq!(std::fs::read(out.join("dados/mapa.bin")).unwrap(), body);
        assert_eq!(host.done.load(Ordering::Relaxed), 700_002);
        assert_eq!(engine.session.get().unwrap().with_torrents(|t| t.count()), 0, "nothing is shared after the end");
        std::fs::rename(&out, dir.join("final")).unwrap();

        // Refused by the list (another download has it), or waiting for a choice: nothing is written.
        let taken = Watcher { taken: true, ..Default::default() };
        assert!(engine.download(&net, &uri, &out, &[], None, None, &taken, &stop).await.unwrap_err().is::<Fatal>());
        let ask = Watcher { pick: Some(None), ..Default::default() };
        assert!(engine.download(&net, &uri, &out, &[], None, None, &ask, &stop).await.unwrap_err().is::<NeedsChoice>());
        assert!(!out.exists());

        // Only one of the files.
        let one = Watcher { pick: Some(Some("dados/mapa.bin")), ..Default::default() };
        let run = engine.download(&net, &uri, &out, &[], None, None, &one, &stop);
        tokio::time::timeout(Duration::from_secs(40), run).await.expect("in time").unwrap();
        assert_eq!(std::fs::read(out.join("dados/mapa.bin")).unwrap(), body);
        engine.session.get().unwrap().stop().await;
        seeder.stop().await;
        let _ = std::fs::remove_dir_all(dir);
    }
}
