use crate::policy::{NetworkPolicy, PolicyViolation};
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use std::{error::Error as StdError, net::SocketAddr, sync::Arc, time::Duration};
use velocity_core::VelocityError;

#[derive(Debug, Clone)]
pub struct ClientConfig {
    pub policy: NetworkPolicy,
    pub connect_timeout: Duration,
    pub user_agent: String,
    /// Max idle pooled connections per host (we open several in parallel).
    pub pool_max_idle_per_host: usize,
    pub max_redirects: usize,
}

impl Default for ClientConfig {
    fn default() -> Self {
        Self {
            policy: NetworkPolicy::default(),
            connect_timeout: Duration::from_secs(15),
            user_agent: concat!("VELOCITY/", env!("CARGO_PKG_VERSION")).into(),
            pool_max_idle_per_host: 32,
            max_redirects: 10,
        }
    }
}

/// DNS resolver that drops answers pointing at non-public addresses.
struct PolicyResolver {
    policy: NetworkPolicy,
}

impl Resolve for PolicyResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let policy = self.policy.clone();
        Box::pin(async move {
            let host = name.as_str().to_string();
            let addrs: Vec<SocketAddr> =
                tokio::net::lookup_host((host.as_str(), 0)).await?.collect();
            let allowed: Vec<SocketAddr> = addrs
                .iter()
                .copied()
                .filter(|a| policy.check_ip(a.ip()).is_ok())
                .collect();
            if allowed.is_empty() {
                let e: Box<dyn StdError + Send + Sync> = Box::new(PolicyViolation(format!(
                    "{host} resolves only to non-public addresses ({})",
                    addrs
                        .iter()
                        .map(|a| a.ip().to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                )));
                return Err(e);
            }
            let it: Addrs = Box::new(allowed.into_iter());
            Ok(it)
        })
    }
}

pub fn build_client(cfg: &ClientConfig) -> Result<reqwest::Client, VelocityError> {
    let policy = cfg.policy.clone();
    let max = cfg.max_redirects;
    let redirect = reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() >= max {
            return attempt.error(PolicyViolation("too many redirects".into()));
        }
        match policy.check_url(attempt.url()) {
            Ok(()) => attempt.follow(),
            Err(v) => attempt.error(v),
        }
    });
    reqwest::Client::builder()
        .user_agent(cfg.user_agent.clone())
        .connect_timeout(cfg.connect_timeout)
        .pool_max_idle_per_host(cfg.pool_max_idle_per_host)
        .tcp_nodelay(true)
        .redirect(redirect)
        .dns_resolver(Arc::new(PolicyResolver {
            policy: cfg.policy.clone(),
        }))
        .build()
        .map_err(|e| VelocityError::Other(format!("cannot build http client: {e}")))
}

/// Map a reqwest error to a classified VELOCITY error. Policy violations
/// surfaced through redirects or DNS become `Blocked` (permanent).
pub fn map_reqwest_error(e: reqwest::Error) -> VelocityError {
    let mut src: Option<&(dyn StdError + 'static)> = Some(&e);
    while let Some(s) = src {
        if let Some(v) = s.downcast_ref::<PolicyViolation>() {
            return VelocityError::Blocked(v.0.clone());
        }
        src = s.source();
    }
    if e.is_timeout() {
        VelocityError::Timeout(e.to_string())
    } else if let Some(status) = e.status() {
        VelocityError::HttpStatus {
            status: status.as_u16(),
            retry_after_ms: None,
        }
    } else {
        VelocityError::Network(format_chain(&e))
    }
}

fn format_chain(e: &dyn StdError) -> String {
    let mut s = e.to_string();
    let mut src = e.source();
    while let Some(x) = src {
        s.push_str(": ");
        s.push_str(&x.to_string());
        src = x.source();
    }
    s
}

/// True if `e` means a pooled keep-alive connection was already closed by the
/// server when the request was written ("connection closed before message
/// completed"). The request never reached the server, so it is safe to send
/// it again at once on a fresh connection; this is a client-side race, not a
/// server failure, and must not use up the retry budget.
pub fn is_stale_connection(e: &reqwest::Error) -> bool {
    let mut src: Option<&(dyn StdError + 'static)> = Some(e);
    while let Some(s) = src {
        if let Some(h) = s.downcast_ref::<hyper::Error>() {
            return h.is_incomplete_message();
        }
        src = s.source();
    }
    false
}

/// `send()` that resends once, immediately, when the connection was closed
/// before any response arrived (usually a stale pooled keep-alive
/// connection; see [`is_stale_connection`]). Like browsers, only one such
/// free resend: a server that keeps closing connections goes through the
/// normal, counted, backed-off retry path.
/// Only for idempotent requests without a streaming body (GET/HEAD).
pub async fn send_idempotent(
    rb: reqwest::RequestBuilder,
) -> Result<reqwest::Response, reqwest::Error> {
    let mut tries = 0;
    loop {
        let Some(this) = rb.try_clone() else {
            return rb.send().await;
        };
        match this.send().await {
            Err(e) if tries < 1 && is_stale_connection(&e) => {
                tries += 1;
                tracing::debug!("stale pooled connection, resending");
            }
            r => return r,
        }
    }
}
