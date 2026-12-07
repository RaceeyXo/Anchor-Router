//! Tiny HTTP layer. Swappable so tests never touch the real network.

use std::future::Future;
use std::time::{Duration, Instant};

pub const USER_AGENT: &str = "anchor-router/0.1";

#[derive(Debug, Clone, PartialEq)]
pub struct Response {
    /// 0 means the request never got a response.
    pub status: u16,
    pub body: String,
    pub latency_ms: f64,
    pub error: Option<String>,
}

pub trait Fetcher: Sync {
    fn get(&self, url: &str) -> impl Future<Output = Response> + Send;
}

pub struct ReqwestFetcher {
    client: reqwest::Client,
}

impl ReqwestFetcher {
    pub fn new(timeout: Duration) -> Result<Self, reqwest::Error> {
        let client = reqwest::Client::builder()
            .timeout(timeout)
            .user_agent(USER_AGENT)
            .build()?;
        Ok(Self { client })
    }
}

impl Fetcher for ReqwestFetcher {
    async fn get(&self, url: &str) -> Response {
        let start = Instant::now();
        let resp = match self.client.get(url).send().await {
            Ok(resp) => resp,
            Err(e) => return failed(start, &e), // DNS, TLS, timeout, refused...
        };
        let status = resp.status().as_u16();
        match resp.bytes().await {
            Ok(bytes) => Response {
                status,
                body: String::from_utf8_lossy(&bytes).into_owned(),
                latency_ms: ms(start),
                error: None,
            },
            Err(e) => failed(start, &e),
        }
    }
}

fn failed(start: Instant, e: &reqwest::Error) -> Response {
    Response {
        status: 0,
        body: String::new(),
        latency_ms: ms(start),
        error: Some(describe(e)),
    }
}

/// reqwest's own message is often just "error sending request"; the cause
/// (connection refused, timed out, bad certificate) is further down the chain.
fn describe(e: &reqwest::Error) -> String {
    let mut text = e.to_string();
    let mut source = std::error::Error::source(e);
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}

fn ms(start: Instant) -> f64 {
    (start.elapsed().as_secs_f64() * 10_000.0).round() / 10.0
}
