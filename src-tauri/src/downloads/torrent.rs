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

/// P2P blocklist covering non-public IPv4 and IPv6 ranges so peers on this PC or LAN are refused.
const PRIVATE_PEER_BLOCKLIST: &str = "\
private-0:0.0.0.0-0.255.255.255\n\
private-10:10.0.0.0-10.255.255.255\n\
private-cgnat:100.64.0.0-100.127.255.255\n\
private-loopback:127.0.0.0-127.255.255.255\n\
private-linklocal:169.254.0.0-169.254.255.255\n\
private-172:172.16.0.0-172.31.255.255\n\
private-192:192.168.0.0-192.168.255.255\n\
private-multicast:224.0.0.0-255.255.255.255\n\
private-v6-unspec:::-::\n\
private-v6-loopback:::1-::1\n\
private-v6-ula:fc00::-fdff:ffff:ffff:ffff:ffff:ffff:ffff:ffff\n\
private-v6-ll:fe80::-febf:ffff:ffff:ffff:ffff:ffff:ffff:ffff\n\
private-v6-mc:ff00::-ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff\n";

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
    /// Tests run a local seeder and tracker on 127.0.0.1.
    allow_local: bool,
}

impl Engine {
    pub fn new(folder: PathBuf) -> Self {
        Self::new_with_local(folder, false)
    }

    pub fn new_with_local(folder: PathBuf, allow_local: bool) -> Self {
        Self { limit: AtomicU32::new(0), folder, session: OnceCell::new(), allow_local }
    }

    /// `known` are the hashes of the downloads in the list; anything else the engine
    /// remembers is from a removed download.
    async fn session(&self, known: &[String]) -> Result<Arc<Session>> {
        self.session
            .get_or_try_init(|| async {
                // reqwest 0.13, inside the engine, asks for the process-wide provider.
                let _ = rustls::crypto::ring::default_provider().install_default();
                std::fs::create_dir_all(&self.folder)?;
                let blocklist_url = if self.allow_local {
                    None
                } else {
                    let bl_path = self.folder.join("private-ranges.p2p");
                    std::fs::write(&bl_path, PRIVATE_PEER_BLOCKLIST)?;
                    let url = reqwest::Url::from_file_path(&bl_path).map_err(|()| anyhow!("caminho inválido para lista de bloqueio"))?;
                    Some(url.to_string())
                };
                let options = SessionOptions {
                    dht: Some(librqbit::DhtSessionConfig { persistence: None, ..Default::default() }),
                    fastresume: true,
                    persistence: Some(SessionPersistenceConfig::Json { folder: Some(self.folder.clone()) }),
                    disable_local_service_discovery: true,
                    blocklist_url,
                    ..Default::default()
                };
                let session = Session::new_with_opts(self.folder.clone(), options)
                    .await
                    .context(crate::i18n::msg("err.downloads.torrent_engine_failed"))?;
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
        let (torrent, remembered) = tokio::select! {
            _ = stop.cancelled() => bail!(Stopped),
            t = async {
                match self.remembered(&session, had, folder).await {
                    Some(t) => Ok((t, true)),
                    None => self.open(&session, net, uri, folder, host).await.map(|t| (t, false)),
                }
            } => t?,
        };
        if let Some(only) = only {
            session.update_only_files(&torrent, &only.iter().copied().collect()).await?;
        } else if remembered {
            let count = torrent.with_metadata(|m| m.file_infos.len()).unwrap_or(0);
            if count > 0 {
                session.update_only_files(&torrent, &(0..count).collect()).await?;
            }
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
                let why = stats.error.unwrap_or_default();
                // Forget it: trying again opens the files from the start.
                let _ = session.delete(torrent.id().into(), false).await;
                if why.is_empty() {
                    bail!("{}", crate::i18n::msg("err.downloads.torrent_stopped"));
                }
                return Err(anyhow!(why).context(crate::i18n::msg("err.downloads.torrent_stopped")));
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
            let clean = if self.allow_local { uri.to_string() } else { sanitize_magnet(uri).await? };
            AddTorrent::from_url(clean)
        } else {
            let raw = net.get_limited(net.file_url(uri)?, MAX_TORRENT_FILE).await?;
            let clean = if self.allow_local { raw } else { sanitize_torrent_bytes(&raw).await? };
            AddTorrent::from_bytes(clean)
        };
        // Only the list of files first: nothing touches the disk before it is checked.
        let list = AddTorrentOptions { list_only: true, ..Default::default() };
        let found = tokio::time::timeout(FIND_TIMEOUT, session.add_torrent(source, Some(list)))
            .await
            .map_err(|_| anyhow!(crate::i18n::msg("err.downloads.torrent_no_peers")))?
            .map_err(|e| anyhow!(e).context(crate::i18n::msg("err.downloads.torrent_open_failed")))?;
        let found = match found {
            AddTorrentResponse::ListOnly(found) => found,
            _ => bail!("{}", crate::i18n::msg("err.downloads.torrent_open_failed")),
        };
        let hash = found.info_hash.as_string();
        if !host.hash(&hash) {
            bail!(Fatal(crate::i18n::msg("err.downloads.torrent_already_listed")));
        }
        let mut inside = Vec::new();
        for file in found.info.iter_file_details() {
            let parts: Vec<_> = file.filename.iter_components().collect();
            if files::safe_relative(parts.iter().map(|p| p.as_ref())).is_none() {
                bail!(Fatal(crate::i18n::msg("err.downloads.torrent_invalid_filename")));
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
            bail!(Fatal(crate::i18n::msg("err.downloads.no_disk_space")));
        }
        let seen_peers = if self.allow_local {
            found.seen_peers
        } else {
            found.seen_peers.into_iter().filter(|p| !link::is_private_ip(p.ip())).collect()
        };
        let torrent_bytes = if self.allow_local {
            found.torrent_bytes.to_vec()
        } else {
            sanitize_torrent_bytes(&found.torrent_bytes).await?
        };
        let options = AddTorrentOptions {
            output_folder: Some(folder.to_string_lossy().into_owned()),
            // The folder is this download's own; what is there is what it already has.
            overwrite: true,
            only_files: only,
            initial_peers: Some(seen_peers),
            ..Default::default()
        };
        match session.add_torrent(AddTorrent::from_bytes(torrent_bytes), Some(options)).await? {
            AddTorrentResponse::Added(_, t) => Ok(t),
            AddTorrentResponse::AlreadyManaged(_, t) if t.output_folder() == folder => Ok(t),
            AddTorrentResponse::AlreadyManaged(_, t) => {
                session.delete(t.id().into(), false).await?;
                bail!("{}", crate::i18n::msg("err.downloads.torrent_other_folder"))
            }
            AddTorrentResponse::ListOnly(_) => bail!("{}", crate::i18n::msg("err.downloads.torrent_open_failed")),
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

/// Keeps only public http/https/udp trackers whose host is public and resolves only to public IPs.
async fn tracker_is_public(raw: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(raw.trim()) else { return false };
    if !matches!(url.scheme(), "http" | "https" | "udp") || !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    let Some(host) = url.host_str() else { return false };
    let clean = host.trim_end_matches('.').to_ascii_lowercase();
    if let Ok(ip) = clean.trim_start_matches('[').trim_end_matches(']').parse::<std::net::IpAddr>() {
        return !link::is_private_ip(ip);
    }
    if !clean.contains('.') || clean.ends_with(".localhost") || clean.ends_with(".local") || clean.ends_with(".internal") {
        return false;
    }
    let port = url.port_or_known_default().unwrap_or(80);
    let Ok(Ok(addrs)) = tokio::time::timeout(Duration::from_secs(5), tokio::net::lookup_host((clean.as_str(), port))).await else {
        return false;
    };
    let mut any = false;
    for addr in addrs {
        if link::is_private_ip(addr.ip()) {
            return false;
        }
        any = true;
    }
    any
}

async fn sanitize_magnet(raw: &str) -> Result<String> {
    let mut url = reqwest::Url::parse(raw.trim())
        .map_err(|_| anyhow!(crate::i18n::msg("err.downloads.invalid_magnet")))?;
    let pairs: Vec<(String, String)> = url.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
    let mut kept: Vec<(String, String)> = Vec::with_capacity(pairs.len());
    for (k, v) in pairs {
        if k == "tr" || k == "ws" || k == "as" {
            if tracker_is_public(&v).await {
                kept.push((k, v));
            }
        } else {
            kept.push((k, v));
        }
    }
    url.query_pairs_mut().clear().extend_pairs(kept);
    Ok(url.to_string())
}

fn bencode_bytes(data: &[u8], pos: usize) -> Option<(&[u8], usize)> {
    let colon = data.get(pos..)?.iter().position(|b| *b == b':')? + pos;
    let len: usize = std::str::from_utf8(data.get(pos..colon)?).ok()?.parse().ok()?;
    let start = colon + 1;
    let end = start.checked_add(len)?;
    Some((data.get(start..end)?, end))
}

fn bencode_value_end(data: &[u8], pos: usize, depth: usize) -> Option<usize> {
    if depth > 64 {
        return None;
    }
    match *data.get(pos)? {
        b'i' => {
            let rel = data.get(pos + 1..)?.iter().position(|b| *b == b'e')?;
            Some(pos + 1 + rel + 1)
        }
        b'l' => {
            let mut cur = pos + 1;
            while *data.get(cur)? != b'e' {
                cur = bencode_value_end(data, cur, depth + 1)?;
            }
            Some(cur + 1)
        }
        b'd' => {
            let mut cur = pos + 1;
            while *data.get(cur)? != b'e' {
                let (_, next) = bencode_bytes(data, cur)?;
                cur = bencode_value_end(data, next, depth + 1)?;
            }
            Some(cur + 1)
        }
        b'0'..=b'9' => bencode_bytes(data, pos).map(|(_, end)| end),
        _ => None,
    }
}

fn collect_bencode_strings(data: &[u8], pos: usize, out: &mut Vec<String>, depth: usize) -> Option<usize> {
    if depth > 8 {
        return None;
    }
    match *data.get(pos)? {
        b'l' => {
            let mut cur = pos + 1;
            while *data.get(cur)? != b'e' {
                cur = collect_bencode_strings(data, cur, out, depth + 1)?;
            }
            Some(cur + 1)
        }
        b'0'..=b'9' => {
            let (bytes, end) = bencode_bytes(data, pos)?;
            if let Ok(s) = std::str::from_utf8(bytes) {
                out.push(s.to_string());
            }
            Some(end)
        }
        _ => bencode_value_end(data, pos, depth + 1),
    }
}

fn write_bencode_str(out: &mut Vec<u8>, s: &[u8]) {
    out.extend_from_slice(s.len().to_string().as_bytes());
    out.push(b':');
    out.extend_from_slice(s);
}

/// Strips private/local trackers and web-seeds from a `.torrent` file while copying the raw
/// `info` dictionary byte-for-byte so the info hash never changes.
async fn sanitize_torrent_bytes(data: &[u8]) -> Result<Vec<u8>> {
    if data.first() != Some(&b'd') {
        bail!("{}", crate::i18n::msg("err.downloads.invalid_torrent"));
    }
    let mut cur = 1usize;
    let mut trackers: Vec<String> = Vec::new();
    let mut preserved: Vec<(&[u8], &[u8])> = Vec::new();
    while cur < data.len() && data[cur] != b'e' {
        let (key, val_start) = bencode_bytes(data, cur)
            .ok_or_else(|| anyhow!(crate::i18n::msg("err.downloads.invalid_torrent")))?;
        let val_end = bencode_value_end(data, val_start, 0)
            .ok_or_else(|| anyhow!(crate::i18n::msg("err.downloads.invalid_torrent")))?;
        match key {
            b"announce" | b"announce-list" => {
                let _ = collect_bencode_strings(data, val_start, &mut trackers, 0);
            }
            // Drop web-seeds (BEP 19) so untrusted torrents cannot direct HTTP requests to LAN.
            b"url-list" => {}
            _ => preserved.push((key, &data[val_start..val_end])),
        }
        cur = val_end;
    }
    let mut public: Vec<String> = Vec::new();
    for t in trackers {
        if !public.contains(&t) && tracker_is_public(&t).await {
            public.push(t);
        }
    }
    let mut entries: Vec<(Vec<u8>, Vec<u8>)> = preserved.into_iter().map(|(k, v)| (k.to_vec(), v.to_vec())).collect();
    if let Some(first) = public.first() {
        let mut encoded = Vec::new();
        write_bencode_str(&mut encoded, first.as_bytes());
        entries.push((b"announce".to_vec(), encoded));
        let mut list = vec![b'l', b'l'];
        for t in &public {
            write_bencode_str(&mut list, t.as_bytes());
        }
        list.extend_from_slice(b"ee");
        entries.push((b"announce-list".to_vec(), list));
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    let mut out = Vec::with_capacity(data.len());
    out.push(b'd');
    for (k, v) in entries {
        write_bencode_str(&mut out, &k);
        out.extend_from_slice(&v);
    }
    out.push(b'e');
    Ok(out)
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

        let engine = Engine::new_with_local(dir.join("motor"), true);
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

    #[tokio::test]
    async fn production_engine_blocks_private_peers_and_strips_private_trackers() {
        let dir = std::env::temp_dir().join(format!("friendo-bt-sec-{}", uuid::Uuid::new_v4()));
        // 1. Magnet tracker & web-seed sanitization
        let hash = "0123456789abcdef0123456789abcdef01234567";
        let dirty_magnet = format!(
            "magnet:?xt=urn:btih:{hash}&dn=Demo\
             &tr=http%3A%2F%2F127.0.0.1%3A8080%2Fannounce\
             &tr=http%3A%2F%2F192.168.1.1%2Fannounce\
             &tr=udp%3A%2F%2F%5B%3A%3A1%5D%3A6969%2Fannounce\
             &tr=udp%3A%2F%2F1.1.1.1%3A6969%2Fannounce\
             &ws=http%3A%2F%2F10.0.0.1%2Ffile.bin"
        );
        let clean_magnet = sanitize_magnet(&dirty_magnet).await.unwrap();
        assert!(clean_magnet.contains("1.1.1.1"), "{clean_magnet}");
        assert!(!clean_magnet.contains("127.0.0.1") && !clean_magnet.contains("192.168.1.1") && !clean_magnet.contains("10.0.0.1"), "{clean_magnet}");

        // 2. .torrent sanitization keeps exact info_hash while stripping private announce/url-list
        let origin = dir.join("origem");
        std::fs::create_dir_all(&origin).unwrap();
        std::fs::write(origin.join("demo.bin"), b"hello torrent").unwrap();
        let created = create_torrent(
            &origin,
            CreateTorrentOptions {
                name: Some("Demo"),
                trackers: vec!["http://127.0.0.1:9999/announce".into(), "udp://1.1.1.1:6969/announce".into()],
                ..Default::default()
            },
            &librqbit::spawn_utils::BlockingSpawner::new(1),
        )
        .await
        .unwrap();
        let raw_bytes = created.as_bytes().unwrap();
        let orig_hash = created.info_hash();
        let clean_bytes = sanitize_torrent_bytes(&raw_bytes).await.unwrap();
        let text = String::from_utf8_lossy(&clean_bytes);
        assert!(text.contains("1.1.1.1") && !text.contains("127.0.0.1"), "{text}");

        // 3. Production Engine loads private-peer blocklist
        let prod = Engine::new(dir.join("prod"));
        let session = prod.session(&[]).await.unwrap();
        for private_ip in ["127.0.0.1", "10.0.0.5", "172.16.1.1", "192.168.0.1", "100.64.0.1", "169.254.169.254", "::1", "fc00::1", "fe80::1"] {
            assert!(session.blocklist.has(private_ip.parse().unwrap()), "must block {private_ip}");
        }
        for public_ip in ["1.1.1.1", "8.8.8.8", "2606:4700:4700::1111"] {
            assert!(!session.blocklist.has(public_ip.parse().unwrap()), "must allow {public_ip}");
        }
        // Sanity check sanitized torrent parses in librqbit with identical info_hash
        let resp = session
            .add_torrent(AddTorrent::from_bytes(clean_bytes), Some(AddTorrentOptions { list_only: true, ..Default::default() }))
            .await
            .unwrap();
        match resp {
            AddTorrentResponse::ListOnly(info) => assert_eq!(info.info_hash, orig_hash),
            _ => panic!("expected ListOnly"),
        }
        session.stop().await;
        let _ = std::fs::remove_dir_all(dir);
    }
}
