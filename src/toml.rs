//! SEP-1: fetch and parse an anchor's stellar.toml.

use std::collections::BTreeMap;

use ::toml::{Table, Value};

use crate::http::Fetcher;

/// stellar.toml key -> the SEP it serves.
pub const SERVICE_KEYS: [(&str, &str); 6] = [
    ("WEB_AUTH_ENDPOINT", "sep10"),
    ("TRANSFER_SERVER", "sep6"),
    ("KYC_SERVER", "sep12"),
    ("TRANSFER_SERVER_SEP0024", "sep24"),
    ("DIRECT_PAYMENT_SERVER", "sep31"),
    ("ANCHOR_QUOTE_SERVER", "sep38"),
];

#[derive(Debug, Clone, PartialEq)]
pub struct Currency {
    pub code: String,
    pub issuer: Option<String>,
    pub status: Option<String>,
    pub anchor_asset_type: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StellarToml {
    pub domain: String,
    pub org_name: Option<String>,
    pub network_passphrase: Option<String>,
    pub signing_key: Option<String>,
    /// sep -> url, ordered by sep name.
    pub endpoints: BTreeMap<String, String>,
    pub currencies: Vec<Currency>,
}

#[derive(Debug, thiserror::Error)]
pub enum TomlError {
    #[error("could not fetch {url}: {detail}")]
    Fetch { url: String, detail: String },
    #[error("invalid stellar.toml: {0}")]
    Parse(String),
}

pub fn toml_url(domain: &str) -> String {
    format!("https://{domain}/.well-known/stellar.toml")
}

fn string(table: &Table, key: &str) -> Option<String> {
    table.get(key).and_then(Value::as_str).map(str::to_owned)
}

pub fn parse_toml(domain: &str, text: &str) -> Result<StellarToml, TomlError> {
    let data: Table = text
        .parse()
        .map_err(|e: ::toml::de::Error| TomlError::Parse(e.message().to_owned()))?;

    let endpoints = SERVICE_KEYS
        .iter()
        .filter_map(|(key, sep)| {
            let url = data.get(*key)?.as_str()?;
            (!url.is_empty()).then(|| (sep.to_string(), url.trim_end_matches('/').to_owned()))
        })
        .collect();

    let currencies = data
        .get("CURRENCIES")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_table)
        .map(|c| Currency {
            code: string(c, "code").unwrap_or_else(|| "?".to_owned()),
            issuer: string(c, "issuer"),
            status: string(c, "status"),
            anchor_asset_type: string(c, "anchor_asset_type"),
        })
        .collect();

    Ok(StellarToml {
        domain: domain.to_owned(),
        org_name: data
            .get("DOCUMENTATION")
            .and_then(Value::as_table)
            .and_then(|doc| string(doc, "ORG_NAME")),
        network_passphrase: string(&data, "NETWORK_PASSPHRASE"),
        signing_key: string(&data, "SIGNING_KEY"),
        endpoints,
        currencies,
    })
}

pub async fn fetch_toml(domain: &str, fetcher: &impl Fetcher) -> Result<StellarToml, TomlError> {
    let url = toml_url(domain);
    let resp = fetcher.get(&url).await;
    if resp.status != 200 {
        let detail = resp
            .error
            .unwrap_or_else(|| format!("HTTP {}", resp.status));
        return Err(TomlError::Fetch { url, detail });
    }
    parse_toml(domain, &resp.body)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOML: &str = include_str!("../tests/fixtures/stellar.toml");

    #[test]
    fn parses_endpoints_and_strips_trailing_slash() {
        let t = parse_toml("anchor.example", TOML).unwrap();
        assert_eq!(t.org_name.as_deref(), Some("Example Anchor"));
        assert_eq!(t.endpoints["sep24"], "https://anchor.example/sep24");
        assert_eq!(
            t.endpoints.keys().map(String::as_str).collect::<Vec<_>>(),
            ["sep10", "sep12", "sep24", "sep38"]
        );
        assert_eq!(t.currencies[0].code, "USDC");
        assert_eq!(
            t.network_passphrase.as_deref(),
            Some("Test SDF Network ; September 2015")
        );
    }

    #[test]
    fn rejects_invalid_toml() {
        let err = parse_toml("anchor.example", "NOT = = toml").unwrap_err();
        assert!(err.to_string().starts_with("invalid stellar.toml: "));
    }
}
