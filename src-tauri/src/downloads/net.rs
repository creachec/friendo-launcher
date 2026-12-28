//! HTTP for sources and files. Every address, redirects included, must be on the internet:
//! a source cannot make the launcher talk to this PC or to the home network.
use super::link;
use anyhow::{anyhow, bail, Context, Result};
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::{redirect, Client, Url};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MAX_REDIRECTS: usize = 10;
const UA: &str = concat!("FriendoLauncher/", env!("CARGO_PKG_VERSION"));

/// Drops private addresses, so a public name that points to 192.168.x.x does not work either.
struct PublicOnly;

impl Resolve for PublicOnly {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let found = tokio::net::lookup_host((name.as_str(), 0)).await?;
            let public: Vec<_> = found.filter(|a| !link::is_private_ip(a.ip())).collect();
            if public.is_empty() {
                return Err(crate::i18n::msg("err.downloads.address_not_allowed").into());
            }
            Ok(Box::new(public.into_iter()) as Addrs)
        })
    }
}

/// Shared speed limit of the direct downloads.
#[derive(Default)]
pub struct Throttle {
    /// Bytes per second; 0 is no limit.
    limit: AtomicU64,
    /// When the next bytes may be read.
    next: Mutex<Option<Instant>>,
}

impl Throttle {
    pub fn set(&self, bytes_per_second: u64) {
        self.limit.store(bytes_per_second, Ordering::Relaxed);
        *self.next.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// Waits for the time these bytes take at the limit.
    pub async fn wait(&self, bytes: usize) {
        let limit = self.limit.load(Ordering::Relaxed);
        if limit == 0 {
            return;
        }
        let until = {
            let mut next = self.next.lock().unwrap_or_else(|e| e.into_inner());
            let now = Instant::now();
            let until = next.filter(|n| *n > now).unwrap_or(now) + Duration::from_secs_f64(bytes as f64 / limit as f64);
            *next = Some(until);
            until
        };
        tokio::time::sleep_until(until.into()).await;
    }
}

#[derive(Clone)]
pub struct Net {
    pub throttle: Arc<Throttle>,
    pub client: Client,
    /// Tests serve files from this machine.
    local: bool,
}

impl Net {
    pub fn new() -> Result<Self> {
        Self::build(false)
    }

    #[cfg(test)]
    pub fn for_tests() -> Self {
        Self::build(true).unwrap()
    }

    pub fn is_local(&self) -> bool {
        self.local
    }

    fn build(local: bool) -> Result<Self> {
        let policy = redirect::Policy::custom(move |attempt| {
            if attempt.previous().len() >= MAX_REDIRECTS {
                attempt.error(crate::i18n::msg("err.downloads.too_many_redirects"))
            } else if local || link::allowed_url(attempt.url()) {
                attempt.follow()
            } else {
                attempt.error(crate::i18n::msg("err.downloads.redirect_disallowed"))
            }
        });
        let mut builder = Client::builder()
            .user_agent(UA)
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(45))
            .no_proxy()
            .redirect(policy);
        if !local {
            builder = builder.dns_resolver(Arc::new(PublicOnly));
        }
        Ok(Self { throttle: Arc::default(), client: builder.build()?, local })
    }

    pub fn file_url(&self, raw: &str) -> Result<Url> {
        if self.local {
            return Ok(Url::parse(raw)?);
        }
        link::file_url(raw).ok_or_else(|| anyhow!(crate::i18n::msg("err.downloads.link_not_allowed")))
    }

    /// A small file, whole in memory. Stops at `max` bytes whatever the server declares.
    pub async fn get_limited(&self, url: Url, max: usize) -> Result<Vec<u8>> {
        let mut resp = self
            .client
            .get(url)
            .send()
            .await
            .context(crate::i18n::msg("err.downloads.server_no_response"))?;
        if !resp.status().is_success() {
            bail!(
                "{}",
                crate::i18n::msg_params(
                    "err.downloads.server_http_status",
                    serde_json::json!({ "status": resp.status().as_u16() })
                )
            );
        }
        let mut out = Vec::new();
        while let Some(chunk) = resp
            .chunk()
            .await
            .context(crate::i18n::msg("err.downloads.connection_dropped"))?
        {
            if out.len() + chunk.len() > max {
                bail!("{}", crate::i18n::msg("err.downloads.file_too_large"));
            }
            out.extend_from_slice(&chunk);
        }
        Ok(out)
    }
}
