//! Downloads the files of a direct link, one after the other, continuing where they stopped.
use super::files;
use super::net::Net;
use anyhow::{anyhow, bail, Context, Result};
use reqwest::header::{HeaderMap, ACCEPT_ENCODING, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, ETAG, IF_RANGE, LAST_MODIFIED, RANGE};
use reqwest::{StatusCode, Url};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;

const MAX_FAILURES: u32 = 6;

/// One file of the download and what is needed to continue it after a pause.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Part {
    pub uri: String,
    pub name: Option<String>,
    pub total: Option<u64>,
    /// ETag or date of the file: if it changed, the download starts again.
    pub tag: Option<String>,
    pub done: bool,
}

/// The link answered with a web page: the user finishes it in the browser.
#[derive(Debug)]
pub struct IsPage;
impl std::fmt::Display for IsPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("@@i18n:err.downloads.is_page")
    }
}
impl std::error::Error for IsPage {}

/// Paused or cancelled by the user.
#[derive(Debug)]
pub struct Stopped;
impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("parado")
    }
}
impl std::error::Error for Stopped {}

/// An error that trying again does not fix.
#[derive(Debug)]
pub struct Fatal(pub String);
impl std::fmt::Display for Fatal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Fatal {}

fn percent_decode(raw: &str) -> String {
    let b = raw.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| raw.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn split_params(raw: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut in_quotes = false;
    let mut escaped = false;
    for (idx, ch) in raw.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_quotes => escaped = true,
            '"' => in_quotes = !in_quotes,
            ';' if !in_quotes => {
                out.push(&raw[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    out.push(&raw[start..]);
    out
}

fn file_name(headers: &HeaderMap, url: &Url, index: usize) -> String {
    let disposition = headers.get(CONTENT_DISPOSITION).map(|v| String::from_utf8_lossy(v.as_bytes()).into_owned()).unwrap_or_default();
    let field = |key: &str| {
        split_params(&disposition).into_iter().map(str::trim).find_map(|p| {
            let (k, v) = p.split_once('=')?;
            k.trim().eq_ignore_ascii_case(key).then(|| v.trim().trim_matches('"').to_string())
        })
    };
    let name = field("filename*")
        .and_then(|v| v.split_once("''").map(|(_, n)| percent_decode(n)))
        .or_else(|| field("filename"))
        .or_else(|| url.path_segments().and_then(|mut s| s.next_back()).map(percent_decode))
        .unwrap_or_default();
    files::clean_name(&name, &format!("arquivo-{}", index + 1))
}

/// Start and full size of a `Content-Range: bytes 5-9/10`.
fn content_range(headers: &HeaderMap) -> Option<(u64, Option<u64>)> {
    let raw = headers.get(CONTENT_RANGE)?.to_str().ok()?.trim().strip_prefix("bytes ")?;
    let (range, total) = raw.split_once('/')?;
    Some((range.split_once('-')?.0.parse().ok()?, total.parse().ok()))
}

fn header(headers: &HeaderMap, name: reqwest::header::HeaderName) -> Option<String> {
    headers.get(name)?.to_str().ok().map(str::to_string)
}

pub trait Progress: Send + Sync {
    /// Called when a part learns its name, size or that it ended: worth saving.
    fn parts(&self, parts: &[Part]);
    fn bytes(&self, done: u64, total: Option<u64>);
}

async fn on_disk(folder: &Path, part: &Part) -> u64 {
    let Some(name) = &part.name else { return 0 };
    tokio::fs::metadata(folder.join(name)).await.map(|m| m.len()).unwrap_or(0)
}

/// Runs until every part is on disk, or until `stop`: what was written stays for next time.
pub async fn download(net: &Net, folder: &Path, parts: &mut [Part], progress: &dyn Progress, stop: &CancellationToken) -> Result<()> {
    tokio::fs::create_dir_all(folder)
        .await
        .context(crate::i18n::msg("err.downloads.folder_create_failed"))?;
    for i in 0..parts.len() {
        if parts[i].done {
            let present = on_disk(folder, &parts[i]).await;
            let intact = present > 0 && parts[i].total.is_none_or(|t| present == t);
            if !intact {
                parts[i].done = false;
                parts[i].tag = None;
                progress.parts(parts);
            }
        }
        let mut failures = 0;
        while !parts[i].done {
            let before = on_disk(folder, &parts[i]).await;
            match fetch_part(net, folder, parts, i, progress, stop).await {
                Ok(()) => {
                    parts[i].done = true;
                    progress.parts(parts);
                }
                Err(e) if e.is::<Fatal>() || e.is::<IsPage>() || e.is::<Stopped>() => return Err(e),
                Err(e) => {
                    failures = if on_disk(folder, &parts[i]).await > before { 1 } else { failures + 1 };
                    if failures >= MAX_FAILURES {
                        return Err(e);
                    }
                    tokio::select! {
                        _ = stop.cancelled() => bail!(Stopped),
                        _ = tokio::time::sleep(Duration::from_secs(1 << failures.min(5))) => {}
                    }
                }
            }
        }
    }
    Ok(())
}

async fn fetch_part(net: &Net, folder: &Path, parts: &mut [Part], i: usize, progress: &dyn Progress, stop: &CancellationToken) -> Result<()> {
    let have = on_disk(folder, &parts[i]).await;
    if have > 0 && parts[i].total == Some(have) {
        return Ok(());
    }
    let url = net.file_url(&parts[i].uri).map_err(|e| anyhow!(Fatal(e.to_string())))?;
    // Compressed answers would make the byte count and the ranges meaningless.
    let mut req = net.client.get(url).header(ACCEPT_ENCODING, "identity");
    // Without a tag there is no way to know that the rest is of the same file: start again.
    let resume = have > 0 && parts[i].tag.is_some();
    if let (true, Some(tag)) = (resume, &parts[i].tag) {
        req = req.header(RANGE, format!("bytes={have}-")).header(IF_RANGE, tag);
    }
    let mut resp = tokio::select! {
        _ = stop.cancelled() => bail!(Stopped),
        resp = req.send() => resp.context(crate::i18n::msg("err.downloads.server_no_response"))?,
    };
    let status = resp.status();
    if status == StatusCode::RANGE_NOT_SATISFIABLE {
        parts[i].tag = None;
        bail!("{}", crate::i18n::msg("err.downloads.server_no_resume"));
    }
    if status.is_client_error() && status != StatusCode::TOO_MANY_REQUESTS && status != StatusCode::REQUEST_TIMEOUT {
        let why = match status.as_u16() {
            404 | 410 => crate::i18n::msg("err.downloads.file_gone"),
            401 | 403 => crate::i18n::msg("err.downloads.link_forbidden"),
            n => crate::i18n::msg_params("err.downloads.server_refused_status", serde_json::json!({ "status": n })),
        };
        bail!(Fatal(why));
    }
    if !status.is_success() {
        bail!(
            "{}",
            crate::i18n::msg_params(
                "err.downloads.server_http_status",
                serde_json::json!({ "status": status.as_u16() })
            )
        );
    }
    let headers = resp.headers().clone();
    let is_html = header(&headers, CONTENT_TYPE).is_some_and(|t| t.to_ascii_lowercase().starts_with("text/html"));
    let is_attachment = header(&headers, CONTENT_DISPOSITION).is_some_and(|d| d.to_ascii_lowercase().starts_with("attachment"));
    if is_html && !is_attachment {
        bail!(IsPage);
    }

    let range = (status == StatusCode::PARTIAL_CONTENT).then(|| content_range(&headers)).flatten();
    let start = match range {
        Some((at, _)) if resume && at == have => have,
        Some(_) => {
            parts[i].tag = None;
            bail!("{}", crate::i18n::msg("err.downloads.server_wrong_chunk"));
        }
        None if status == StatusCode::PARTIAL_CONTENT => {
            bail!("{}", crate::i18n::msg("err.downloads.server_invalid_response"));
        }
        None => 0,
    };
    // Not `resp.content_length()`: it is about the body as decoded.
    let length = header(&headers, CONTENT_LENGTH).and_then(|v| v.parse::<u64>().ok());
    let total = match range {
        Some((_, total)) => total.or(length.map(|l| start + l)),
        None => length,
    };
    if parts[i].name.is_none() {
        let mut name = file_name(&headers, resp.url(), i);
        if parts.iter().any(|p| p.name.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(&name))) {
            name = format!("{}-{name}", i + 1);
        }
        parts[i].name = Some(name);
    }
    let path = folder.join(parts[i].name.as_deref().unwrap_or_default());
    // When restarting from byte 0 (e.g. file changed on server), discard old bytes BEFORE
    // persisting the new tag so a crash never pairs old disk bytes with a newer tag.
    if start == 0 && have > 0 {
        let _ = tokio::fs::remove_file(&path).await;
    }
    parts[i].total = total;
    let new_tag = header(&headers, ETAG).filter(|t| !t.starts_with("W/")).or_else(|| header(&headers, LAST_MODIFIED));
    parts[i].tag = if status == StatusCode::PARTIAL_CONTENT {
        new_tag.or_else(|| parts[i].tag.clone())
    } else {
        new_tag
    };
    progress.parts(parts);

    if let Some(total) = total {
        let missing = total.saturating_sub(start);
        let dir = folder.to_path_buf();
        let free = tokio::task::spawn_blocking(move || files::free_space(&dir)).await.ok().flatten();
        if free.is_some_and(|free| free < missing) {
            bail!(Fatal(crate::i18n::msg("err.downloads.no_disk_space")));
        }
    }

    let known: u64 = parts[..i].iter().filter_map(|p| p.total).sum();
    let all: Option<u64> = parts.iter().map(|p| p.total).sum();
    let mut file = tokio::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(start > 0)
        .truncate(start == 0)
        .open(&path)
        .await
        .context(crate::i18n::msg("err.downloads.disk_write_failed"))?;
    let mut written = start;
    progress.bytes(known + written, all);
    let result = loop {
        let chunk = tokio::select! {
            _ = stop.cancelled() => break Err(anyhow!(Stopped)),
            chunk = resp.chunk() => chunk,
        };
        match chunk {
            Ok(Some(chunk)) => {
                if total.is_some_and(|t| written + chunk.len() as u64 > t) {
                    break Err(anyhow!(crate::i18n::msg("err.downloads.server_too_much_data")));
                }
                if let Err(e) = file.write_all(&chunk).await {
                    break Err(anyhow!(Fatal(format!("{}: {e}", crate::i18n::msg("err.downloads.disk_write_failed")))));
                }
                written += chunk.len() as u64;
                progress.bytes(known + written, all);
                tokio::select! {
                    _ = stop.cancelled() => break Err(anyhow!(Stopped)),
                    _ = net.throttle.wait(chunk.len()) => {}
                }
            }
            Ok(None) => break Ok(()),
            Err(e) => break Err(anyhow!(e).context(crate::i18n::msg("err.downloads.connection_dropped"))),
        }
    };
    // Waits for the last write: the size on disk is where the next run continues.
    file.flush().await?;
    drop(file);
    result?;
    match total {
        Some(t) if written < t => bail!("{}", crate::i18n::msg("err.downloads.connection_dropped_early")),
        Some(_) => {}
        None => parts[i].total = Some(written),
    }
    Ok(())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::io::AsyncReadExt;
    use tokio::net::TcpListener;

    #[derive(Default)]
    pub struct Log(Mutex<Vec<Part>>, Mutex<(u64, Option<u64>)>);
    impl Progress for Log {
        fn parts(&self, parts: &[Part]) {
            *self.0.lock().unwrap() = parts.to_vec();
        }
        fn bytes(&self, done: u64, total: Option<u64>) {
            *self.1.lock().unwrap() = (done, total);
        }
    }

    /// A tiny file server: cuts the first answer of `/corta` in half and honours ranges.
    pub async fn server(body: Vec<u8>, seen: Arc<Mutex<Vec<String>>>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else { return };
                let (body, seen) = (body.clone(), seen.clone());
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 8192];
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase();
                    let path = req.split_whitespace().nth(1).unwrap_or("").to_string();
                    let first = !seen.lock().unwrap().iter().any(|r| r.starts_with(&path));
                    let from = req.lines().find_map(|l| l.strip_prefix("range: bytes=")).and_then(|r| r.trim_end_matches('-').parse::<usize>().ok());
                    seen.lock().unwrap().push(format!("{path} {from:?}"));
                    let (head, data): (String, &[u8]) = match (path.as_str(), from) {
                        ("/pagina", _) => ("200 OK\r\ncontent-type: text/html; charset=utf-8".into(), b"<html>"),
                        ("/sumiu", _) => ("404 Not Found".into(), b""),
                        (_, Some(at)) if at < body.len() => {
                            (format!("206 Partial Content\r\netag: \"v1\"\r\ncontent-range: bytes {at}-{}/{}", body.len() - 1, body.len()), &body[at..])
                        }
                        _ => ("200 OK\r\netag: \"v1\"\r\ncontent-disposition: attachment; filename=\"../..\\Meu Jogo.zip\"".into(), &body),
                    };
                    let sent = if path == "/corta" && first { &data[..data.len() / 2] } else { data };
                    let _ = socket.write_all(format!("HTTP/1.1 {head}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", data.len()).as_bytes()).await;
                    let _ = socket.write_all(sent).await;
                });
            }
        });
        address
    }

    fn part(uri: String) -> Part {
        Part { uri, ..Default::default() }
    }

    #[tokio::test]
    async fn continues_a_cut_download_and_joins_the_parts_progress() {
        let body: Vec<u8> = (0..300_000u32).map(|n| n as u8).collect();
        let seen = Arc::new(Mutex::new(vec![]));
        let base = server(body.clone(), seen.clone()).await;
        let dir = std::env::temp_dir().join(format!("friendo-http-{}", uuid::Uuid::new_v4()));
        let mut parts = vec![part(format!("{base}/corta")), part(format!("{base}/b"))];
        let log = Log::default();
        download(&Net::for_tests(), &dir, &mut parts, &log, &CancellationToken::new()).await.unwrap();
        assert!(parts.iter().all(|p| p.done));
        assert_eq!(parts[0].name.as_deref(), Some("Meu Jogo.zip"), "a name from the server is only a name");
        assert_eq!(parts[1].name.as_deref(), Some("2-Meu Jogo.zip"));
        assert_eq!(std::fs::read(dir.join("Meu Jogo.zip")).unwrap(), body);
        assert_eq!(std::fs::read(dir.join("2-Meu Jogo.zip")).unwrap(), body);
        assert_eq!(*log.1.lock().unwrap(), (600_000, Some(600_000)));
        assert!(seen.lock().unwrap().contains(&"/corta Some(150000)".to_string()), "{:?}", seen.lock().unwrap());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn the_speed_limit_holds() {
        let base = server(vec![1; 300_000], Arc::default()).await;
        let dir = std::env::temp_dir().join(format!("friendo-http-{}", uuid::Uuid::new_v4()));
        let net = Net::for_tests();
        net.throttle.set(400_000);
        let start = std::time::Instant::now();
        download(&net, &dir, &mut [part(format!("{base}/a"))], &Log::default(), &CancellationToken::new()).await.unwrap();
        assert!(start.elapsed() > Duration::from_millis(600), "{:?}", start.elapsed());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn a_page_or_a_missing_file_is_said_at_once() {
        let base = server(vec![1], Arc::default()).await;
        let dir = std::env::temp_dir().join(format!("friendo-http-{}", uuid::Uuid::new_v4()));
        let net = Net::for_tests();
        let e = download(&net, &dir, &mut [part(format!("{base}/pagina"))], &Log::default(), &CancellationToken::new()).await.unwrap_err();
        assert!(e.is::<IsPage>());
        let e = download(&net, &dir, &mut [part(format!("{base}/sumiu"))], &Log::default(), &CancellationToken::new()).await.unwrap_err();
        assert!(e.to_string().contains("err.downloads.file_gone"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn the_real_client_refuses_this_machine() {
        let base = server(vec![1], Arc::default()).await;
        let net = Net::new().unwrap();
        assert!(net.file_url(&base).is_err());
        // Even a public-looking name that resolves here.
        assert!(net.client.get(base.replace("127.0.0.1", "localhost")).send().await.is_err());
    }

    #[test]
    fn content_disposition_respects_semicolons_inside_quotes() {
        let mut headers = HeaderMap::new();
        headers.insert(
            CONTENT_DISPOSITION,
            reqwest::header::HeaderValue::from_bytes(r#"attachment; filename="Jogo; Edição.zip"; size=123"#.as_bytes()).unwrap(),
        );
        let url = Url::parse("https://example.org/fallback.bin").unwrap();
        assert_eq!(file_name(&headers, &url, 0), "Jogo; Edição.zip");
    }

    #[tokio::test]
    async fn redownloads_done_part_if_missing_from_disk() {
        let body: Vec<u8> = (0..10_000u32).map(|n| (n % 251) as u8).collect();
        let base = server(body.clone(), Arc::default()).await;
        let dir = std::env::temp_dir().join(format!("friendo-http-miss-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut parts = vec![Part {
            uri: format!("{base}/ok"),
            name: Some("Meu Jogo.zip".into()),
            total: Some(body.len() as u64),
            tag: Some("\"v1\"".into()),
            done: true,
        }];
        download(&Net::for_tests(), &dir, &mut parts, &Log::default(), &CancellationToken::new()).await.unwrap();
        assert!(parts[0].done);
        assert_eq!(std::fs::read(dir.join("Meu Jogo.zip")).unwrap(), body);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
