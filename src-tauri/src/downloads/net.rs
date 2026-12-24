//! HTTP for sources and files. Every address, redirects included, must be on the internet:
//! a source cannot make the launcher talk to this PC or to the home network.
use super::link;
use anyhow::{anyhow, bail, Context, Result};
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::{redirect, Client, Url};
use std::sync::Arc;
use std::time::Duration;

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
                return Err("endereço não permitido".into());
            }
            Ok(Box::new(public.into_iter()) as Addrs)
        })
    }
}

#[derive(Clone)]
pub struct Net {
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
                attempt.error("redirecionamentos demais")
            } else if local || link::allowed_url(attempt.url()) {
                attempt.follow()
            } else {
                attempt.error("redirecionamento não permitido")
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
        Ok(Self { client: builder.build()?, local })
    }

    pub fn file_url(&self, raw: &str) -> Result<Url> {
        if self.local {
            return Ok(Url::parse(raw)?);
        }
        link::file_url(raw).ok_or_else(|| anyhow!("link não permitido"))
    }

    /// A small file, whole in memory. Stops at `max` bytes whatever the server declares.
    pub async fn get_limited(&self, url: Url, max: usize) -> Result<Vec<u8>> {
        let mut resp = self.client.get(url).send().await.context("o endereço não respondeu")?;
        if !resp.status().is_success() {
            bail!("o endereço respondeu com erro {}", resp.status().as_u16());
        }
        let mut out = Vec::new();
        while let Some(chunk) = resp.chunk().await.context("a conexão caiu")? {
            if out.len() + chunk.len() > max {
                bail!("o arquivo é grande demais");
            }
            out.extend_from_slice(&chunk);
        }
        Ok(out)
    }
}
