//! Probe an anchor's live SEP endpoints and report what actually works.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{SecondsFormat, Utc};
use futures::future::join_all;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::http::{Fetcher, Response};
use crate::strkey::random_account_id;
use crate::toml::{fetch_toml, StellarToml};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EndpointStatus {
    Up,
    /// Reachable, but /info needs a SEP-10 token.
    AuthRequired,
    /// Responded 2xx but the body is not what the SEP specifies.
    Invalid,
    Down,
}

impl EndpointStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Up => "up",
            Self::AuthRequired => "auth_required",
            Self::Invalid => "invalid",
            Self::Down => "down",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EndpointCheck {
    pub sep: String,
    pub url: String,
    pub status: EndpointStatus,
    pub http_status: u16,
    pub latency_ms: f64,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AnchorReport {
    pub domain: String,
    /// UTC, RFC 3339.
    pub checked_at: String,
    pub toml_ok: bool,
    pub org_name: Option<String>,
    pub network_passphrase: Option<String>,
    pub checks: Vec<EndpointCheck>,
    /// Asset code -> sorted capabilities, e.g. {"USDC": ["sep24:deposit"]}.
    pub assets: BTreeMap<String, Vec<String>>,
    pub error: Option<String>,
}

impl AnchorReport {
    /// True only if the stellar.toml loaded and every advertised endpoint is up.
    pub fn healthy(&self) -> bool {
        self.toml_ok && self.checks.iter().all(|c| c.status == EndpointStatus::Up)
    }
}

/// (asset code, capability) pairs found in one endpoint's /info.
type Capabilities = Vec<(String, String)>;

fn classify(resp: &Response) -> EndpointStatus {
    match resp.status {
        401 | 403 => EndpointStatus::AuthRequired,
        200..=299 => EndpointStatus::Up,
        _ => EndpointStatus::Down, // no response, 5xx, and everything else
    }
}

fn json_object(resp: &Response) -> Option<Map<String, Value>> {
    match serde_json::from_str(&resp.body) {
        Ok(Value::Object(map)) => Some(map),
        _ => None,
    }
}

/// JSON truthiness as the SEP fields are used: absent, null, false, 0 and
/// empty values all mean "not set".
fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}

fn check(
    sep: &str,
    url: &str,
    status: EndpointStatus,
    detail: Option<String>,
    resp: &Response,
) -> EndpointCheck {
    EndpointCheck {
        sep: sep.to_owned(),
        url: url.to_owned(),
        status,
        http_status: resp.status,
        latency_ms: resp.latency_ms,
        detail,
    }
}

async fn check_sep10(url: &str, toml: &StellarToml, fetcher: &impl Fetcher) -> EndpointCheck {
    let resp = fetcher
        .get(&format!("{url}?account={}", random_account_id()))
        .await;
    let mut status = classify(&resp);
    let mut detail = resp.error.clone();
    if status == EndpointStatus::Up {
        match json_object(&resp) {
            Some(body) if body.contains_key("transaction") => {
                let declared = body.get("network_passphrase");
                let expected = toml.network_passphrase.as_deref().unwrap_or("");
                if !expected.is_empty()
                    && truthy(declared)
                    && declared.and_then(Value::as_str) != Some(expected)
                {
                    status = EndpointStatus::Invalid;
                    detail = Some("network_passphrase differs from stellar.toml".to_owned());
                }
            }
            _ => {
                status = EndpointStatus::Invalid;
                detail = Some("no challenge transaction in response".to_owned());
            }
        }
    }
    check("sep10", url, status, detail, &resp)
}

async fn check_info(sep: &str, url: &str, fetcher: &impl Fetcher) -> (EndpointCheck, Capabilities) {
    let resp = fetcher.get(&format!("{url}/info")).await;
    let mut status = classify(&resp);
    let mut detail = resp.error.clone();
    let mut found = Capabilities::new();
    if status == EndpointStatus::Up {
        match json_object(&resp) {
            Some(info) => found = collect_assets(sep, &info),
            None => {
                status = EndpointStatus::Invalid;
                detail = Some("/info did not return a JSON object".to_owned());
            }
        }
    }
    (check(sep, url, status, detail, &resp), found)
}

fn collect_assets(sep: &str, info: &Map<String, Value>) -> Capabilities {
    let mut found = Capabilities::new();
    let entries = |key: &str| {
        info.get(key)
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
    };
    match sep {
        "sep6" | "sep24" => {
            for direction in ["deposit", "withdraw"] {
                for (code, cfg) in entries(direction) {
                    if cfg.is_object() && truthy(cfg.get("enabled")) {
                        found.push((code.clone(), format!("{sep}:{direction}")));
                    }
                }
            }
        }
        "sep31" => {
            for (code, cfg) in entries("receive") {
                // enabled defaults to true when the anchor leaves it out
                let enabled = cfg.get("enabled").is_none() || truthy(cfg.get("enabled"));
                if cfg.is_object() && enabled {
                    found.push((code.clone(), "sep31:receive".to_owned()));
                }
            }
        }
        "sep38" => {
            let assets = info.get("assets").and_then(Value::as_array);
            for entry in assets.into_iter().flatten() {
                // "stellar:USDC:G..." -> USDC, "iso4217:BRL" -> BRL
                let code = entry
                    .get("asset")
                    .and_then(Value::as_str)
                    .and_then(|asset| asset.split(':').nth(1));
                if let Some(code) = code {
                    found.push((code.to_owned(), "sep38:quote".to_owned()));
                }
            }
        }
        _ => {}
    }
    found
}

pub async fn probe_anchor(domain: &str, fetcher: &impl Fetcher) -> AnchorReport {
    let checked_at = Utc::now().to_rfc3339_opts(SecondsFormat::Secs, false);
    let toml = match fetch_toml(domain, fetcher).await {
        Ok(toml) => toml,
        Err(e) => {
            return AnchorReport {
                domain: domain.to_owned(),
                checked_at,
                toml_ok: false,
                org_name: None,
                network_passphrase: None,
                checks: Vec::new(),
                assets: BTreeMap::new(),
                error: Some(e.to_string()),
            }
        }
    };

    // SEP-12 has no unauthenticated endpoint worth probing.
    let probes = toml
        .endpoints
        .iter()
        .filter(|(sep, _)| sep.as_str() != "sep12")
        .map(|(sep, url)| {
            let toml = &toml;
            async move {
                if sep == "sep10" {
                    (check_sep10(url, toml, fetcher).await, Capabilities::new())
                } else {
                    check_info(sep, url, fetcher).await
                }
            }
        });

    let mut checks = Vec::new();
    let mut assets: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (endpoint, found) in join_all(probes).await {
        checks.push(endpoint);
        for (code, capability) in found {
            assets.entry(code).or_default().insert(capability);
        }
    }

    AnchorReport {
        domain: domain.to_owned(),
        checked_at,
        toml_ok: true,
        org_name: toml.org_name,
        network_passphrase: toml.network_passphrase,
        checks,
        assets: assets
            .into_iter()
            .map(|(code, caps)| (code, caps.into_iter().collect()))
            .collect(),
        error: None,
    }
}
