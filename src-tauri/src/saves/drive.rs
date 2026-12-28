//! Google Drive with the user's own OAuth client. Scope `drive.file`: the launcher only sees
//! the files it created, never the rest of the Drive.
use anyhow::{anyhow, bail, Context, Result};
use base64::Engine;
use reqwest::{Client, Response, StatusCode, Url};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::net::TcpListener;

const SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
const FOLDER: &str = "Friendo Launcher Saves";
/// Google asks for multiples of 256 KB.
const CHUNK: u64 = 8 * 1024 * 1024;
const LOGIN_WAIT: Duration = Duration::from_secs(5 * 60);
const MAX_DOWNLOAD: u64 = 3 * 1024 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct Endpoints {
    pub login: String,
    pub token: String,
    pub revoke: String,
    pub api: String,
    pub upload: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            login: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token: "https://oauth2.googleapis.com/token".into(),
            revoke: "https://oauth2.googleapis.com/revoke".into(),
            api: "https://www.googleapis.com/drive/v3".into(),
            upload: "https://www.googleapis.com/upload/drive/v3".into(),
        }
    }
}

/// OAuth client credentials: either the user's own Google Cloud Desktop client
/// (`client_id` + `client_secret`) or the launcher's shared OAuth PKCE broker
/// (`broker_url`, keeping the app's `client_secret` strictly server-side).
#[derive(Clone, Default)]
pub struct Credentials {
    pub client_id: String,
    pub client_secret: String,
    pub refresh_token: String,
    pub broker_url: Option<String>,
}

/// Google no longer accepts the saved connection: the user has to connect again.
#[derive(Debug)]
pub struct Expired;
impl std::fmt::Display for Expired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("@@i18n:err.saves.drive_session_expired")
    }
}
impl std::error::Error for Expired {}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudBackup {
    pub id: String,
    pub created_at: i64,
    pub newest: Option<i64>,
    pub pc: String,
    pub size: u64,
    pub hash: String,
    #[serde(skip)]
    pub pc_id: String,
}

/// What goes beside an uploaded backup, to list it without downloading.
pub struct Label<'a> {
    pub name: String,
    pub game: &'a str,
    pub pc: &'a str,
    pub pc_id: &'a str,
    pub created_at: i64,
    pub newest: Option<i64>,
    pub hash: &'a str,
}

pub struct Drive {
    http: Client,
    at: Endpoints,
    /// Refresh token it came from, the access token, and when it ends.
    access: Mutex<Option<(String, String, Instant)>>,
}

fn random() -> String {
    format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple())
}

/// Google's own error, in the user's words.
async fn checked(response: Response) -> Result<Response> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let text = response.text().await.unwrap_or_default();
    bail!(match status {
        _ if text.contains("accessNotConfigured") || text.contains("SERVICE_DISABLED") => {
            crate::i18n::msg("err.saves.drive_api_disabled")
        }
        _ if text.contains("storageQuotaExceeded") => crate::i18n::msg("err.saves.drive_quota_full"),
        StatusCode::NOT_FOUND => crate::i18n::msg("err.saves.drive_backup_missing"),
        s => crate::i18n::msg_params("err.saves.drive_http_status", json!({ "status": s.as_u16() })),
    })
}

/// One value of a Drive search, quoted as Google asks.
fn quoted(value: &str) -> String {
    format!("'{}'", value.replace('\\', "\\\\").replace('\'', "\\'"))
}

pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

impl Drive {
    pub fn new(at: Endpoints) -> Result<Self> {
        let http = Client::builder().connect_timeout(Duration::from_secs(20)).read_timeout(Duration::from_secs(90)).build()?;
        Ok(Self { http, at, access: Mutex::default() })
    }

    fn remember(&self, refresh: &str, token: &Value) -> Result<String> {
        let access = token["access_token"]
            .as_str()
            .ok_or_else(|| anyhow!(crate::i18n::msg("err.saves.drive_unexpected")))?
            .to_string();
        let ends = Instant::now() + Duration::from_secs(token["expires_in"].as_u64().unwrap_or(3600).saturating_sub(120));
        *self.access.lock().unwrap_or_else(|e| e.into_inner()) = Some((refresh.into(), access.clone(), ends));
        Ok(access)
    }

    fn map_token_error(body: &Value) -> anyhow::Error {
        match body["error"].as_str().unwrap_or_default() {
            "invalid_grant" => Expired.into(),
            "invalid_client" | "unauthorized_client" => anyhow!(crate::i18n::msg("err.saves.drive_invalid_client")),
            "oauth_not_configured" => anyhow!(crate::i18n::msg("err.saves.drive_oauth_not_configured")),
            other => anyhow!(crate::i18n::msg_params("err.saves.drive_refused", json!({ "reason": other }))),
        }
    }

    async fn token(&self, form: &[(&str, &str)]) -> Result<Value> {
        let response = self
            .http
            .post(&self.at.token)
            .form(form)
            .send()
            .await
            .context(crate::i18n::msg("err.saves.drive_no_connection"))?;
        let ok = response.status().is_success();
        let body: Value = response
            .json()
            .await
            .context(crate::i18n::msg("err.saves.drive_unexpected"))?;
        if ok {
            return Ok(body);
        }
        Err(Self::map_token_error(&body))
    }

    async fn broker_post(&self, broker_url: &str, path: &str, payload: &Value) -> Result<Value> {
        let url = format!("{}/{path}", broker_url.trim_end_matches('/'));
        let response = self
            .http
            .post(url)
            .json(payload)
            .send()
            .await
            .context(crate::i18n::msg("err.saves.drive_broker_unreachable"))?;
        let ok = response.status().is_success();
        let body: Value = response
            .json()
            .await
            .context(crate::i18n::msg("err.saves.drive_unexpected"))?;
        if ok {
            return Ok(body);
        }
        Err(Self::map_token_error(&body))
    }

    /// Queries the shared metadata proxy for its public Google OAuth `clientId`.
    /// Returns `Ok(None)` when explicitly disabled or on HTTP 404 (older proxy), and `Err`
    /// on transient transport/5xx errors so callers never cache temporary failures.
    pub async fn broker_config(&self, broker_url: &str) -> Result<Option<String>> {
        let url = format!("{}/v1/oauth/google-drive/config", broker_url.trim_end_matches('/'));
        let response = self
            .http
            .get(url)
            .timeout(Duration::from_secs(4))
            .send()
            .await
            .context(crate::i18n::msg("err.saves.drive_broker_unreachable"))?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !response.status().is_success() {
            bail!(
                "{}",
                crate::i18n::msg_params(
                    "err.saves.drive_broker_status",
                    json!({ "status": response.status().as_u16() })
                )
            );
        }
        let body: Value = response
            .json()
            .await
            .context(crate::i18n::msg("err.saves.drive_unexpected"))?;
        let enabled = body["enabled"].as_bool().unwrap_or(false);
        let client_id = body["clientId"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        Ok(if enabled { client_id } else { None })
    }

    /// Opens Google's sign-in in the user's browser and waits for the answer on this PC only.
    /// Returns the refresh token.
    pub async fn connect(&self, who: &Credentials, open: impl FnOnce(&str) -> Result<()>) -> Result<String> {
        self.connect_with_locale(who, crate::i18n::LOCALE_PT_BR, open).await
    }

    /// Same as [`Self::connect`], localizing the browser callback confirmation page.
    pub async fn connect_with_locale(
        &self,
        who: &Credentials,
        locale: &str,
        open: impl FnOnce(&str) -> Result<()>,
    ) -> Result<String> {
        let using_broker = who.broker_url.as_deref().is_some() && who.client_secret.is_empty();
        let client_id = if using_broker {
            let broker = who.broker_url.as_deref().unwrap_or_default();
            self.broker_config(broker)
                .await?
                .ok_or_else(|| anyhow!(crate::i18n::msg("err.saves.drive_broker_inactive")))?
        } else {
            who.client_id.clone()
        };
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let redirect = format!("http://127.0.0.1:{}", listener.local_addr()?.port());
        let (verifier, state) = (random(), random());
        let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier));
        let url = Url::parse_with_params(
            &self.at.login,
            [
                ("client_id", client_id.as_str()),
                ("redirect_uri", &redirect),
                ("response_type", "code"),
                ("scope", SCOPE),
                ("access_type", "offline"),
                ("code_challenge", &challenge),
                ("code_challenge_method", "S256"),
                ("state", &state),
                ("prompt", "consent"),
            ],
        )?;
        open(url.as_str())?;
        let code = tokio::time::timeout(LOGIN_WAIT, answer(&listener, &state, locale))
            .await
            .map_err(|_| anyhow!(crate::i18n::msg("err.saves.drive_login_timeout")))??;
        let token = if let Some(broker) = who.broker_url.as_deref().filter(|_| using_broker) {
            self.broker_post(
                broker,
                "v1/oauth/google-drive/exchange",
                &json!({ "code": code, "codeVerifier": verifier, "redirectUri": redirect }),
            )
            .await?
        } else {
            self.token(&[
                ("client_id", &who.client_id),
                ("client_secret", &who.client_secret),
                ("code", &code),
                ("code_verifier", &verifier),
                ("grant_type", "authorization_code"),
                ("redirect_uri", &redirect),
            ])
            .await?
        };
        if !token["scope"].as_str().unwrap_or_default().split(' ').any(|s| s == SCOPE) {
            bail!("{}", crate::i18n::msg("err.saves.drive_missing_scope"));
        }
        let refresh = token["refresh_token"]
            .as_str()
            .ok_or_else(|| anyhow!(crate::i18n::msg("err.saves.drive_no_refresh_token")))?;
        self.remember(refresh, &token)?;
        Ok(refresh.into())
    }

    async fn access(&self, who: &Credentials) -> Result<String> {
        if let Some((refresh, access, ends)) = self.access.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            if *refresh == who.refresh_token && *ends > Instant::now() {
                return Ok(access.clone());
            }
        }
        let token = if let Some(broker) = who.broker_url.as_deref().filter(|_| who.client_secret.is_empty()) {
            self.broker_post(
                broker,
                "v1/oauth/google-drive/refresh",
                &json!({ "refreshToken": who.refresh_token }),
            )
            .await?
        } else {
            self.token(&[
                ("client_id", &who.client_id),
                ("client_secret", &who.client_secret),
                ("refresh_token", &who.refresh_token),
                ("grant_type", "refresh_token"),
            ])
            .await?
        };
        self.remember(&who.refresh_token, &token)
    }

    /// Drops the cached access token on this PC without revoking other PCs' tokens at Google.
    pub fn clear_cache(&self) {
        *self.access.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// Takes the permission back at Google (revokes all tokens for this OAuth project on the account).
    pub async fn disconnect(&self, refresh_token: &str) -> Result<()> {
        self.clear_cache();
        checked(self.http.post(&self.at.revoke).form(&[("token", refresh_token)]).send().await?).await?;
        Ok(())
    }

    async fn get(&self, who: &Credentials, path: &str, query: &[(&str, &str)]) -> Result<Response> {
        let access = self.access(who).await?;
        checked(
            self.http
                .get(format!("{}/{path}", self.at.api))
                .bearer_auth(access)
                .query(query)
                .send()
                .await
                .context(crate::i18n::msg("err.saves.drive_no_connection"))?,
        )
        .await
    }

    /// The address of the connected account, to show whose Drive it is.
    pub async fn account(&self, who: &Credentials) -> Result<String> {
        let about: Value = self.get(who, "about", &[("fields", "user(emailAddress)")]).await?.json().await?;
        Ok(about["user"]["emailAddress"].as_str().unwrap_or("Google").into())
    }

    async fn folder(&self, who: &Credentials) -> Result<String> {
        let q = "appProperties has { key='friendo' and value='saves' } and mimeType='application/vnd.google-apps.folder' and trashed=false";
        let found: Value = self.get(who, "files", &[("q", q), ("fields", "files(id)"), ("pageSize", "1")]).await?.json().await?;
        if let Some(id) = found["files"][0]["id"].as_str() {
            return Ok(id.into());
        }
        let body = json!({ "name": FOLDER, "mimeType": "application/vnd.google-apps.folder", "appProperties": { "friendo": "saves" } });
        let made = self.http.post(format!("{}/files", self.at.api)).bearer_auth(self.access(who).await?).json(&body).send().await?;
        let made: Value = checked(made).await?.json().await?;
        made["id"]
            .as_str()
            .map(Into::into)
            .ok_or_else(|| anyhow!(crate::i18n::msg("err.saves.drive_unexpected")))
    }

    /// The backups of a game, from every PC, the newest first.
    pub async fn list(&self, who: &Credentials, game: &str) -> Result<Vec<CloudBackup>> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct File {
            id: String,
            #[serde(default)]
            size: String,
            #[serde(default)]
            app_properties: std::collections::HashMap<String, String>,
        }
        let q = format!("appProperties has {{ key='game' and value={} }} and trashed=false", quoted(game));
        let mut all = Vec::new();
        let mut page_token: Option<String> = None;
        for _ in 0..100 {
            let mut query: Vec<(&str, &str)> = vec![
                ("q", &q),
                ("fields", "nextPageToken,files(id,size,appProperties)"),
                ("pageSize", "200"),
                ("orderBy", "createdTime desc"),
            ];
            if let Some(ref token) = page_token {
                query.push(("pageToken", token.as_str()));
            }
            let page: Value = self.get(who, "files", &query).await?.json().await?;
            let files: Vec<File> = match page.get("files") {
                Some(v) => serde_json::from_value(v.clone())
                    .context(crate::i18n::msg("err.saves.drive_unexpected"))?,
                None => vec![],
            };
            all.extend(files.into_iter().map(|f| {
                let get = |k: &str| f.app_properties.get(k).cloned().unwrap_or_default();
                CloudBackup {
                    created_at: get("created").parse().unwrap_or(0),
                    newest: get("newest").parse().ok(),
                    pc: get("pc"),
                    pc_id: get("pcId"),
                    hash: get("hash"),
                    size: f.size.parse().unwrap_or(0),
                    id: f.id,
                }
            }));
            page_token = page["nextPageToken"].as_str().filter(|t| !t.is_empty()).map(str::to_string);
            if page_token.is_none() {
                break;
            }
        }
        all.sort_by_key(|b| std::cmp::Reverse(b.created_at));
        Ok(all)
    }

    /// Uploads a backup in pieces, continuing from what Google received after a failure.
    pub async fn upload(&self, who: &Credentials, file: &Path, label: &Label<'_>) -> Result<()> {
        let total = tokio::fs::metadata(file).await?.len();
        if total == 0 {
            bail!("{}", crate::i18n::msg("err.saves.drive_empty_backup"));
        }
        let folder = self.folder(who).await?;
        // Google allows 124 bytes for each key with its value.
        let mut pc = label.pc.to_string();
        while pc.len() > 100 {
            pc.pop();
        }
        let body = json!({
            "name": label.name,
            "parents": [folder],
            "appProperties": {
                "game": label.game, "pc": pc, "pcId": label.pc_id, "hash": label.hash,
                "created": label.created_at.to_string(), "newest": label.newest.unwrap_or(0).to_string(),
            },
        });
        let started = self
            .http
            .post(format!("{}/files?uploadType=resumable&fields=id", self.at.upload))
            .bearer_auth(self.access(who).await?)
            .header("X-Upload-Content-Type", "application/zip")
            .header("X-Upload-Content-Length", total)
            .json(&body)
            .send()
            .await
            .context(crate::i18n::msg("err.saves.drive_no_connection"))?;
        let session = checked(started)
            .await?
            .headers()
            .get("location")
            .and_then(|l| l.to_str().ok())
            .map(String::from)
            .ok_or_else(|| anyhow!(crate::i18n::msg("err.saves.drive_unexpected")))?;
        // The session address carries permission to write: only Google may have given it.
        let (to, from) = (Url::parse(&session)?, Url::parse(&self.at.upload)?);
        if to.scheme() != from.scheme() || to.host_str() != from.host_str() {
            bail!("{}", crate::i18n::msg("err.saves.drive_unexpected"));
        }
        let mut input = tokio::fs::File::open(file).await?;
        let (mut at, mut failures) = (0u64, 0u32);
        loop {
            let size = CHUNK.min(total - at);
            let mut piece = vec![0u8; size as usize];
            input.seek(std::io::SeekFrom::Start(at)).await?;
            input.read_exact(&mut piece).await?;
            let sent = self.http.put(&session).header("Content-Range", format!("bytes {at}-{}/{total}", at + size - 1)).body(piece).send().await;
            let answer = match sent {
                Ok(r) if !r.status().is_server_error() => Ok(r),
                other => {
                    failures += 1;
                    if failures > 4 {
                        return Err(other
                            .err()
                            .map(Into::into)
                            .unwrap_or_else(|| anyhow!(crate::i18n::msg("err.saves.drive_down"))))
                        .context(crate::i18n::msg("err.saves.drive_upload_failed"));
                    }
                    tokio::time::sleep(Duration::from_millis(500 << failures)).await;
                    // Asks how much arrived.
                    self.http.put(&session).header("Content-Range", format!("bytes */{total}")).header("Content-Length", 0).send().await
                }
            };
            let Ok(answer) = answer else { continue };
            match answer.status() {
                StatusCode::PERMANENT_REDIRECT => {
                    let received = answer.headers().get("range").and_then(|r| r.to_str().ok()).and_then(|r| r.rsplit_once('-')).and_then(|(_, n)| n.parse::<u64>().ok());
                    let next = received.map_or(0, |n| n + 1);
                    if next >= total {
                        bail!("{}", crate::i18n::msg("err.saves.drive_unexpected"));
                    }
                    if next > at {
                        failures = 0;
                    } else {
                        failures += 1;
                        if failures > 4 {
                            bail!("{}", crate::i18n::msg("err.saves.drive_upload_stalled"));
                        }
                    }
                    at = next;
                }
                s if s.is_server_error() => {}
                _ => {
                    checked(answer).await?;
                    return Ok(());
                }
            }
        }
    }

    pub async fn download(&self, who: &Credentials, id: &str, to: &Path) -> Result<()> {
        if !valid_id(id) {
            bail!("{}", crate::i18n::msg("err.saves.invalid_backup"));
        }
        let mut response = self.get(who, &format!("files/{id}"), &[("alt", "media")]).await?;
        let mut out = tokio::fs::File::create(to).await?;
        let mut total = 0u64;
        while let Some(bytes) = response
            .chunk()
            .await
            .context(crate::i18n::msg("err.saves.drive_connection_dropped"))?
        {
            total += bytes.len() as u64;
            if total > MAX_DOWNLOAD {
                bail!("{}", crate::i18n::msg("err.saves.backup_too_large"));
            }
            out.write_all(&bytes).await?;
        }
        out.flush().await?;
        Ok(())
    }

    pub async fn delete(&self, who: &Credentials, id: &str) -> Result<()> {
        if !valid_id(id) {
            bail!("{}", crate::i18n::msg("err.saves.invalid_backup"));
        }
        checked(self.http.delete(format!("{}/files/{id}", self.at.api)).bearer_auth(self.access(who).await?).send().await?).await?;
        Ok(())
    }
}

/// Waits for Google to send the browser back with the code.
async fn answer(listener: &TcpListener, state: &str, locale: &str) -> Result<String> {
    let en = crate::i18n::is_english(locale);
    loop {
        let (mut socket, _) = listener.accept().await?;
        let (mut request, mut buf) = (Vec::new(), [0u8; 4096]);
        let read = async {
            while !request.windows(4).any(|w| w == b"\r\n\r\n") && request.len() < 32 * 1024 {
                match socket.read(&mut buf).await {
                    Ok(n @ 1..) => request.extend_from_slice(&buf[..n]),
                    _ => break,
                }
            }
        };
        // The browser may open a connection and send nothing in it.
        let _ = tokio::time::timeout(Duration::from_secs(3), read).await;
        let request = String::from_utf8_lossy(&request);
        let target = request.strip_prefix("GET ").and_then(|r| r.split(' ').next()).unwrap_or("/");
        let params: std::collections::HashMap<String, String> =
            Url::parse("http://127.0.0.1").and_then(|u| u.join(target)).map(|u| u.query_pairs().into_owned().collect()).unwrap_or_default();
        let ours = params.get("state").is_some_and(|s| s == state);
        let (status, text) = match (ours, params.get("code")) {
            (true, Some(_)) => (
                "200 OK",
                if en {
                    "Done! You can close this tab and return to Friendo Launcher."
                } else {
                    "Pronto! Pode fechar esta aba e voltar ao Friendo Launcher."
                },
            ),
            (true, None) => (
                "200 OK",
                if en {
                    "Google Drive wasn't connected. Return to Friendo Launcher to try again."
                } else {
                    "O Google Drive não foi conectado. Volte ao Friendo Launcher para tentar de novo."
                },
            ),
            _ => ("404 Not Found", ""),
        };
        let lang_attr = if en { "en" } else { "pt-BR" };
        let page = format!("<!doctype html><html lang=\"{lang_attr}\"><meta charset=utf-8><title>Friendo Launcher</title><body style=\"font:20px system-ui;padding:3rem\">{text}");
        let _ = socket.write_all(format!("HTTP/1.1 {status}\r\ncontent-type: text/html; charset=utf-8\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{page}", page.len()).as_bytes()).await;
        let _ = socket.shutdown().await;
        if ours {
            return params
                .get("code")
                .cloned()
                .ok_or_else(|| anyhow!(crate::i18n::msg("err.saves.drive_permission_denied")));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[derive(Default)]
    struct Fake {
        seen: Vec<String>,
        stored: Vec<u8>,
        failed: bool,
        expired: bool,
    }

    /// A small stand-in for Google: login token, one folder, one resumable upload.
    async fn google(state: Arc<Mutex<Fake>>) -> Endpoints {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let location = format!("{base}/sessao");
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else { return };
                let (state, location) = (state.clone(), location.clone());
                tokio::spawn(async move {
                    let mut req = vec![];
                    let mut buf = vec![0u8; 65536];
                    let head = loop {
                        let n = socket.read(&mut buf).await.unwrap_or(0);
                        if n == 0 { return; }
                        req.extend_from_slice(&buf[..n]);
                        if let Some(i) = req.windows(4).position(|w| w == b"\r\n\r\n") { break i + 4; }
                    };
                    let text = String::from_utf8_lossy(&req[..head]).to_string();
                    let header = |k: &str| text.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix(&format!("{k}: ")).map(String::from));
                    let len: usize = header("content-length").and_then(|l| l.parse().ok()).unwrap_or(0);
                    while req.len() < head + len {
                        let n = socket.read(&mut buf).await.unwrap_or(0);
                        if n == 0 { return; }
                        req.extend_from_slice(&buf[..n]);
                    }
                    let body = req[head..].to_vec();
                    let line = text.lines().next().unwrap().to_string();
                    let (status, extra, out): (&str, String, Vec<u8>) = {
                        let mut s = state.lock().unwrap();
                        s.seen.push(format!("{line} {}", if body.len() < 3000 { String::from_utf8_lossy(&body).to_string() } else { String::new() }));
                        if line.contains("/token") {
                            if s.expired { ("400 Bad Request", String::new(), br#"{"error":"invalid_grant"}"#.to_vec()) }
                            else { ("200 OK", String::new(), format!(r#"{{"access_token":"a","expires_in":3600,"refresh_token":"r","scope":"{SCOPE}"}}"#).into_bytes()) }
                        } else if line.starts_with("GET /api/files?") && line.contains("friendo") {
                            ("200 OK", String::new(), br#"{"files":[]}"#.to_vec())
                        } else if line.starts_with("POST /api/files") {
                            ("200 OK", String::new(), br#"{"id":"pasta"}"#.to_vec())
                        } else if line.starts_with("POST /up/files") {
                            ("200 OK", format!("location: {location}\r\n"), vec![])
                        } else if line.starts_with("PUT /sessao") {
                            let range = header("content-range").unwrap();
                            let total: usize = range.rsplit('/').next().unwrap().parse().unwrap();
                            if !range.contains('*') {
                                let from: usize = range.trim_start_matches("bytes ").split('-').next().unwrap().parse().unwrap();
                                assert_eq!(from, s.stored.len());
                                s.stored.extend_from_slice(&body);
                                if !s.failed {
                                    s.failed = true;
                                    // It arrived, but the answer was lost.
                                    ("503 Unavailable", String::new(), vec![])
                                } else if s.stored.len() == total { ("200 OK", String::new(), b"{}".to_vec()) }
                                else { ("308 Resume", format!("range: bytes=0-{}\r\n", s.stored.len() - 1), vec![]) }
                            } else { ("308 Resume", format!("range: bytes=0-{}\r\n", s.stored.len() - 1), vec![]) }
                        } else if line.starts_with("GET /api/files/") {
                            ("200 OK", String::new(), s.stored.clone())
                        } else if line.starts_with("GET /api/files") && line.contains("pageToken=p2") {
                            ("200 OK", String::new(), br#"{"files":[],"nextPageToken":"p3"}"#.to_vec())
                        } else if line.starts_with("GET /api/files") && line.contains("pageToken=p3") {
                            ("200 OK", String::new(), br#"{"files":[{"id":"x3","size":"12","appProperties":{"game":"g","pc":"Quarto","pcId":"p2","hash":"h3","created":"15","newest":"14"}}]}"#.to_vec())
                        } else if line.starts_with("GET /api/files") {
                            ("200 OK", String::new(), br#"{"nextPageToken":"p2","files":[{"id":"x1","size":"9","appProperties":{"game":"g","pc":"Sala","pcId":"p","hash":"h","created":"5","newest":"4"}},{"id":"x2","appProperties":{"created":"9"}}]}"#.to_vec())
                        } else { ("404 Not Found", String::new(), vec![]) }
                    };
                    let _ = socket.write_all(format!("HTTP/1.1 {status}\r\n{extra}content-length: {}\r\nconnection: close\r\n\r\n", out.len()).as_bytes()).await;
                    let _ = socket.write_all(&out).await;
                });
            }
        });
        Endpoints { login: format!("{base}/login"), token: format!("{base}/token"), revoke: format!("{base}/revoke"), api: format!("{base}/api"), upload: format!("{base}/up") }
    }

    fn who() -> Credentials { 
        Credentials { client_id: "id".into(), client_secret: "s".into(), refresh_token: "r".into(), broker_url: None }
    }

    #[tokio::test]
    async fn connects_only_with_the_answer_to_its_own_question() {
        let fake = Arc::new(Mutex::new(Fake::default()));
        let drive = Drive::new(google(fake.clone()).await).unwrap();
        let refresh = drive
            .connect(&who(), |url| {
                let url = Url::parse(url)?;
                let p: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
                assert_eq!(p["scope"], SCOPE);
                assert_eq!(p["code_challenge_method"], "S256");
                assert!(!url.as_str().contains("client_secret"));
                let back = p["redirect_uri"].clone();
                assert!(back.starts_with("http://127.0.0.1:"));
                let state = p["state"].clone();
                tokio::spawn(async move {
                    let forged = reqwest::get(format!("{back}/?state=outro&code=roubado")).await.unwrap();
                    assert_eq!(forged.status(), 404);
                    reqwest::get(format!("{back}/?state={state}&code=certo")).await.unwrap();
                });
                Ok(())
            })
            .await
            .unwrap();
        assert_eq!(refresh, "r");
        let seen = fake.lock().unwrap().seen.join("\n");
        assert!(seen.contains("code=certo") && seen.contains("code_verifier=") && !seen.contains("roubado"), "{seen}");
    }

    #[tokio::test]
    async fn uploads_in_pieces_survives_a_failure_and_downloads_the_same() {
        let fake = Arc::new(Mutex::new(Fake::default()));
        let drive = Drive::new(google(fake.clone()).await).unwrap();
        let file = std::env::temp_dir().join(format!("friendo-drive-{}", uuid::Uuid::new_v4()));
        let body: Vec<u8> = (0..CHUNK as u32 + 70_000).map(|n| (n / 7) as u8).collect();
        std::fs::write(&file, &body).unwrap();
        let label = Label { name: "Nave".into(), game: "g", pc: &"é".repeat(90), pc_id: "p", created_at: 1, newest: None, hash: "h" };
        drive.upload(&who(), &file, &label).await.unwrap();
        assert!(fake.lock().unwrap().stored == body);
        drive.download(&who(), "x1", &file).await.unwrap();
        assert!(std::fs::read(&file).unwrap() == body);
        assert!(drive.download(&who(), "../about", &file).await.is_err());
        std::fs::remove_file(file).unwrap();
        let list = drive.list(&who(), "g").await.unwrap();
        assert_eq!(list.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(), ["x3", "x2", "x1"]);
        assert_eq!((list[2].pc.as_str(), list[2].newest), ("Sala", Some(4)));
    }

    #[tokio::test]
    async fn an_ended_connection_is_told_apart() {
        let fake = Arc::new(Mutex::new(Fake { expired: true, ..Default::default() }));
        let drive = Drive::new(google(fake).await).unwrap();
        assert!(drive.list(&who(), "g").await.unwrap_err().downcast_ref::<Expired>().is_some());
        assert_eq!(quoted("a'b\\"), "'a\\'b\\\\'");
    }

    #[tokio::test]
    async fn connects_and_refreshes_through_shared_broker_without_client_secret() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let srv = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = srv.local_addr().unwrap();
        let base = format!("http://{addr}");

        let server = tokio::spawn(async move {
            for _ in 0..5 {
                let (mut stream, _) = srv.accept().await.unwrap();
                let mut raw = Vec::new();
                let mut buf = [0u8; 4096];
                let head_end = loop {
                    let n = stream.read(&mut buf).await.unwrap();
                    assert!(n > 0, "unexpected EOF reading request headers");
                    raw.extend_from_slice(&buf[..n]);
                    if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                        break pos + 4;
                    }
                };
                let head = String::from_utf8_lossy(&raw[..head_end]).to_string();
                let content_len: usize = head
                    .lines()
                    .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().to_string()))
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
                while raw.len() < head_end + content_len {
                    let n = stream.read(&mut buf).await.unwrap();
                    assert!(n > 0, "unexpected EOF reading request body");
                    raw.extend_from_slice(&buf[..n]);
                }
                let first = head.lines().next().unwrap_or("");
                let req_body = String::from_utf8_lossy(&raw[head_end..head_end + content_len]);
                let (status, body) = if first.starts_with("GET /v1/oauth/google-drive/config") {
                    ("200 OK", r#"{"enabled":true,"clientId":"broker-client-id"}"#)
                } else if first.starts_with("POST /v1/oauth/google-drive/exchange") {
                    assert!(req_body.contains("codeVerifier"), "missing PKCE verifier: {req_body}");
                    (
                        "200 OK",
                        r#"{"access_token":"tok1","refresh_token":"ref1","expires_in":3600,"scope":"https://www.googleapis.com/auth/drive.file"}"#,
                    )
                } else if first.starts_with("POST /v1/oauth/google-drive/refresh") {
                    assert!(req_body.contains("ref1"), "missing refresh token: {req_body}");
                    ("200 OK", r#"{"access_token":"tok2","expires_in":3600}"#)
                } else if first.starts_with("GET /about") {
                    ("200 OK", r#"{"user":{"emailAddress":"gamer@example.com"}}"#)
                } else {
                    panic!("unexpected request: {first}");
                };
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(resp.as_bytes()).await.unwrap();
            }
        });

        let drive = Drive::new(Endpoints {
            login: format!("{base}/login"),
            token: format!("{base}/token"),
            revoke: format!("{base}/revoke"),
            api: base.clone(),
            upload: base.clone(),
        })
        .unwrap();

        assert_eq!(drive.broker_config(&base).await.unwrap().as_deref(), Some("broker-client-id"));

        let mut who = Credentials {
            broker_url: Some(base.clone()),
            ..Default::default()
        };
        let refresh = drive
            .connect(&who, |auth_url| {
                let parsed = Url::parse(auth_url).unwrap();
                let mut redirect = String::new();
                let mut state = String::new();
                for (k, v) in parsed.query_pairs() {
                    if k == "redirect_uri" {
                        redirect = v.into_owned();
                    } else if k == "state" {
                        state = v.into_owned();
                    }
                }
                assert!(auth_url.contains("client_id=broker-client-id"));
                let cb = format!("{redirect}/?code=abc123&state={state}");
                tokio::spawn(async move {
                    let _ = reqwest::get(cb).await;
                });
                Ok(())
            })
            .await
            .unwrap();
        assert_eq!(refresh, "ref1");
        who.refresh_token = refresh;
        drive.clear_cache();
        let email = drive.account(&who).await.unwrap();
        assert_eq!(email, "gamer@example.com");
        server.await.unwrap();
    }

    #[tokio::test]
    async fn broker_config_handles_enabled_disabled_and_transient_server_error() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let srv = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", srv.local_addr().unwrap());
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_srv = calls.clone();

        let server = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = srv.accept().await else { return };
                let idx = calls_srv.fetch_add(1, Ordering::SeqCst);
                tokio::spawn(async move {
                    let mut raw = Vec::new();
                    let mut buf = [0u8; 2048];
                    while !raw.windows(4).any(|w| w == b"\r\n\r\n") && raw.len() < 16 * 1024 {
                        match stream.read(&mut buf).await {
                            Ok(n @ 1..) => raw.extend_from_slice(&buf[..n]),
                            _ => break,
                        }
                    }
                    let (status, body) = match idx {
                        0 => ("200 OK", r#"{"enabled":true,"clientId":"broker-cid-1"}"#),
                        1 => ("200 OK", r#"{"enabled":false,"clientId":"broker-cid-1"}"#),
                        2 => ("500 Internal Server Error", r#"{"error":"temporary_outage"}"#),
                        3 => ("200 OK", r#"{"enabled":true,"clientId":"broker-cid-recovered"}"#),
                        _ => ("404 Not Found", r#"{}"#),
                    };
                    let resp = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                });
            }
        });

        let drive = Drive::new(Endpoints::default()).unwrap();
        assert_eq!(drive.broker_config(&base).await.unwrap().as_deref(), Some("broker-cid-1"));
        assert_eq!(drive.broker_config(&base).await.unwrap(), None);
        let err = drive.broker_config(&base).await.unwrap_err();
        assert!(err.to_string().contains("500"), "{err}");
        // Transient 5xx must not be cached: subsequent healthy response succeeds.
        assert_eq!(drive.broker_config(&base).await.unwrap().as_deref(), Some("broker-cid-recovered"));
        assert_eq!(drive.broker_config(&base).await.unwrap(), None);
        assert_eq!(calls.load(Ordering::SeqCst), 5);
        server.abort();
    }

    #[tokio::test]
    async fn broker_one_click_full_flow_connect_account_upload_list_download_and_refresh() {
        #[derive(Default)]
        struct BrokerState {
            config_hits: usize,
            exchange_hits: usize,
            refresh_hits: usize,
            active_token: String,
            stored: Vec<u8>,
            meta: Value,
        }

        let srv = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", srv.local_addr().unwrap());
        let session_url = format!("{base}/up/session");
        let st = Arc::new(Mutex::new(BrokerState::default()));
        let st_srv = st.clone();

        let server = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = srv.accept().await else { return };
                let (st_srv, session_url) = (st_srv.clone(), session_url.clone());
                tokio::spawn(async move {
                    let mut raw = Vec::new();
                    let mut buf = vec![0u8; 65536];
                    let head_end = loop {
                        let n = socket.read(&mut buf).await.unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        raw.extend_from_slice(&buf[..n]);
                        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                            break pos + 4;
                        }
                    };
                    let head = String::from_utf8_lossy(&raw[..head_end]).to_string();
                    let header = |name: &str| {
                        let needle = format!("{name}:");
                        head.lines().find_map(|l| {
                            let lower = l.to_ascii_lowercase();
                            lower.strip_prefix(&needle).map(|_| l[needle.len()..].trim().to_string())
                        })
                    };
                    let content_len: usize = header("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
                    while raw.len() < head_end + content_len {
                        let n = socket.read(&mut buf).await.unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        raw.extend_from_slice(&buf[..n]);
                    }
                    let body = raw[head_end..head_end + content_len].to_vec();
                    let line = head.lines().next().unwrap_or("").to_string();
                    let auth = header("authorization").unwrap_or_default();

                    let (status, extra, out): (&str, String, Vec<u8>) = {
                        let mut s = st_srv.lock().unwrap();
                        if line.starts_with("GET /v1/oauth/google-drive/config") {
                            s.config_hits += 1;
                            ("200 OK", String::new(), br#"{"enabled":true,"clientId":"broker-1click-cid"}"#.to_vec())
                        } else if line.starts_with("POST /v1/oauth/google-drive/exchange") {
                            s.exchange_hits += 1;
                            let v: Value = serde_json::from_slice(&body).unwrap();
                            assert_eq!(v["code"], "pkce-code-ok");
                            assert!(!v["codeVerifier"].as_str().unwrap_or("").is_empty());
                            assert!(v["redirectUri"].as_str().unwrap_or("").starts_with("http://127.0.0.1:"));
                            s.active_token = "tok-initial".into();
                            (
                                "200 OK",
                                String::new(),
                                format!(
                                    r#"{{"access_token":"tok-initial","refresh_token":"broker-ref-1","expires_in":3600,"scope":"{SCOPE}"}}"#
                                )
                                .into_bytes(),
                            )
                        } else if line.starts_with("POST /v1/oauth/google-drive/refresh") {
                            s.refresh_hits += 1;
                            let v: Value = serde_json::from_slice(&body).unwrap();
                            assert_eq!(v["refreshToken"], "broker-ref-1");
                            s.active_token = "tok-refreshed".into();
                            (
                                "200 OK",
                                String::new(),
                                br#"{"access_token":"tok-refreshed","expires_in":3600}"#.to_vec(),
                            )
                        } else if line.starts_with("GET /api/about") {
                            assert_eq!(auth, format!("Bearer {}", s.active_token));
                            ("200 OK", String::new(), br#"{"user":{"emailAddress":"player@example.com"}}"#.to_vec())
                        } else if line.starts_with("GET /api/files?") && line.contains("friendo") {
                            assert_eq!(auth, format!("Bearer {}", s.active_token));
                            ("200 OK", String::new(), br#"{"files":[]}"#.to_vec())
                        } else if line.starts_with("POST /api/files") {
                            assert_eq!(auth, format!("Bearer {}", s.active_token));
                            ("200 OK", String::new(), br#"{"id":"folder-saves"}"#.to_vec())
                        } else if line.starts_with("POST /up/files") {
                            assert_eq!(auth, format!("Bearer {}", s.active_token));
                            s.meta = serde_json::from_slice(&body).unwrap();
                            ("200 OK", format!("location: {session_url}\r\n"), Vec::new())
                        } else if line.starts_with("PUT /up/session") {
                            s.stored.extend_from_slice(&body);
                            ("200 OK", String::new(), br#"{"id":"cloud-save-1"}"#.to_vec())
                        } else if line.starts_with("GET /api/files/cloud-save-1") {
                            assert_eq!(auth, format!("Bearer {}", s.active_token));
                            ("200 OK", String::new(), s.stored.clone())
                        } else if line.starts_with("GET /api/files") {
                            assert_eq!(auth, format!("Bearer {}", s.active_token));
                            let list_json = json!({
                                "files": [{
                                    "id": "cloud-save-1",
                                    "size": s.stored.len().to_string(),
                                    "appProperties": s.meta["appProperties"],
                                }]
                            });
                            ("200 OK", String::new(), serde_json::to_vec(&list_json).unwrap())
                        } else {
                            ("404 Not Found", String::new(), Vec::new())
                        }
                    };
                    let header_bytes = format!(
                        "HTTP/1.1 {status}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n",
                        out.len()
                    );
                    let _ = socket.write_all(header_bytes.as_bytes()).await;
                    let _ = socket.write_all(&out).await;
                });
            }
        });

        let drive = Drive::new(Endpoints {
            login: format!("{base}/login"),
            token: format!("{base}/token"),
            revoke: format!("{base}/revoke"),
            api: format!("{base}/api"),
            upload: format!("{base}/up"),
        })
        .unwrap();

        let mut who = Credentials {
            broker_url: Some(base.clone()),
            ..Default::default()
        };

        // 1. 1-click connect via PKCE broker + loopback callback (zero real browser).
        let refresh = drive
            .connect(&who, |auth_url| {
                let parsed = Url::parse(auth_url)?;
                let params: std::collections::HashMap<_, _> = parsed.query_pairs().into_owned().collect();
                assert_eq!(params["client_id"], "broker-1click-cid");
                assert_eq!(params["code_challenge_method"], "S256");
                assert_eq!(params["scope"], SCOPE);
                assert!(!auth_url.contains("client_secret"));
                let redirect = params["redirect_uri"].clone();
                let state = params["state"].clone();
                tokio::spawn(async move {
                    let _ = reqwest::get(format!("{redirect}/?state={state}&code=pkce-code-ok")).await;
                });
                Ok(())
            })
            .await
            .unwrap();
        assert_eq!(refresh, "broker-ref-1");
        who.refresh_token = refresh;

        // 2. Account identity using the initial broker access token.
        assert_eq!(drive.account(&who).await.unwrap(), "player@example.com");

        // 3. Resumable upload -> list -> download with byte-for-byte integrity check.
        let dir = std::env::temp_dir().join(format!("friendo-drive-1click-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let src_file = dir.join("save-up.zip");
        let dst_file = dir.join("save-down.zip");
        let payload: Vec<u8> = (0..131_072u32).map(|n| ((n * 17 + 3) % 251) as u8).collect();
        std::fs::write(&src_file, &payload).unwrap();

        let label = Label {
            name: "OpenTTD-save.zip".into(),
            game: "game-1click",
            pc: "Sala",
            pc_id: "pc-sala-1",
            created_at: 1_700_000_000_000,
            newest: Some(1_699_999_999_000),
            hash: "sha256-abc",
        };
        drive.upload(&who, &src_file, &label).await.unwrap();

        let list = drive.list(&who, "game-1click").await.unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "cloud-save-1");
        assert_eq!(list[0].pc, "Sala");
        assert_eq!(list[0].hash, "sha256-abc");
        assert_eq!(list[0].size, payload.len() as u64);

        drive.download(&who, "cloud-save-1", &dst_file).await.unwrap();
        assert_eq!(std::fs::read(&dst_file).unwrap(), payload);

        // 4. Refresh flow via /v1/oauth/google-drive/refresh after cache expiry.
        drive.clear_cache();
        assert_eq!(drive.account(&who).await.unwrap(), "player@example.com");

        {
            let s = st.lock().unwrap();
            assert_eq!(s.config_hits, 1);
            assert_eq!(s.exchange_hits, 1);
            assert_eq!(s.refresh_hits, 1);
            assert_eq!(s.active_token, "tok-refreshed");
        }

        let _ = std::fs::remove_dir_all(&dir);
        server.abort();
    }

}
