//! Port of tests/test_probe.py. A local wiremock server stands in for the
//! anchor, so nothing here touches the real network.

use std::time::Duration;

use anchor_router::http::{Fetcher, ReqwestFetcher, Response};
use anchor_router::{probe_anchor, AnchorReport, EndpointCheck, EndpointStatus};
use serde_json::{json, Value};
use wiremock::matchers::{method, path, query_param_contains};
use wiremock::{Mock, MockServer, ResponseTemplate};

const TOML: &str = include_str!("fixtures/stellar.toml");
const DOMAIN: &str = "anchor.example";
const PASSPHRASE: &str = "Test SDF Network ; September 2015";

/// The fixture advertises https://anchor.example/...; send those requests to
/// the mock server instead, through the real reqwest fetcher.
struct MockAnchor {
    server: MockServer,
    inner: ReqwestFetcher,
}

impl Fetcher for MockAnchor {
    async fn get(&self, url: &str) -> Response {
        let local = url.replacen("https://anchor.example", &self.server.uri(), 1);
        self.inner.get(&local).await
    }
}

impl MockAnchor {
    async fn start() -> Self {
        Self {
            server: MockServer::start().await,
            inner: ReqwestFetcher::new(Duration::from_secs(5)).unwrap(),
        }
    }

    async fn route(&self, at: &str, response: ResponseTemplate) {
        Mock::given(method("GET"))
            .and(path(at))
            .respond_with(response)
            .mount(&self.server)
            .await;
    }

    async fn toml(&self) {
        self.route(
            "/.well-known/stellar.toml",
            ResponseTemplate::new(200).set_body_string(TOML),
        )
        .await;
    }

    async fn sep10(&self, body: Value) {
        Mock::given(method("GET"))
            .and(path("/auth"))
            .and(query_param_contains("account", "G"))
            .respond_with(ok(body))
            .mount(&self.server)
            .await;
    }

    async fn sep10_ok(&self) {
        self.sep10(json!({"transaction": "AAAA", "network_passphrase": PASSPHRASE}))
            .await;
    }

    async fn sep24_ok(&self) {
        self.route(
            "/sep24/info",
            ok(json!({
                "deposit": {"USDC": {"enabled": true}, "EURC": {"enabled": false}},
                "withdraw": {"USDC": {"enabled": true}},
            })),
        )
        .await;
    }

    async fn sep38_ok(&self) {
        self.route(
            "/sep38/info",
            ok(json!({"assets": [{"asset": "stellar:USDC:GABC"}, {"asset": "iso4217:BRL"}]})),
        )
        .await;
    }

    async fn probe(&self) -> AnchorReport {
        probe_anchor(DOMAIN, self).await
    }
}

fn ok(body: Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(body)
}

fn check<'a>(report: &'a AnchorReport, sep: &str) -> &'a EndpointCheck {
    report.checks.iter().find(|c| c.sep == sep).unwrap()
}

#[tokio::test]
async fn healthy_anchor() {
    let anchor = MockAnchor::start().await;
    anchor.toml().await;
    anchor.sep10_ok().await;
    anchor.sep24_ok().await;
    anchor.sep38_ok().await;

    let r = anchor.probe().await;

    assert!(r.toml_ok);
    assert!(r.healthy());
    assert_eq!(r.org_name.as_deref(), Some("Example Anchor"));
    let statuses: Vec<_> = r
        .checks
        .iter()
        .map(|c| (c.sep.as_str(), c.status))
        .collect();
    assert_eq!(
        statuses,
        [
            ("sep10", EndpointStatus::Up),
            ("sep24", EndpointStatus::Up),
            ("sep38", EndpointStatus::Up),
        ]
    );
    assert_eq!(
        r.assets["USDC"],
        ["sep24:deposit", "sep24:withdraw", "sep38:quote"]
    );
    assert_eq!(r.assets["BRL"], ["sep38:quote"]);
}

#[tokio::test]
async fn disabled_assets_are_not_listed() {
    let anchor = MockAnchor::start().await;
    anchor.toml().await;
    anchor.sep10_ok().await;
    anchor.sep24_ok().await;
    anchor.sep38_ok().await;

    let r = anchor.probe().await;

    assert!(!r.assets.contains_key("EURC"));
}

#[tokio::test]
async fn kyc_endpoint_is_never_called() {
    let anchor = MockAnchor::start().await;
    anchor.toml().await;
    anchor.sep10_ok().await;
    anchor.sep24_ok().await;
    anchor.sep38_ok().await;

    let r = anchor.probe().await;

    assert!(r.checks.iter().all(|c| c.sep != "sep12"));
    let requests = anchor.server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 4); // toml, sep10, sep24, sep38
    assert!(requests
        .iter()
        .all(|req| !req.url.path().starts_with("/kyc")));
}

#[tokio::test]
async fn missing_toml() {
    let anchor = MockAnchor::start().await; // nothing mounted: every request is a 404

    let r = anchor.probe().await;

    assert!(!r.toml_ok);
    assert!(!r.healthy());
    assert!(r.checks.is_empty());
    assert_eq!(
        r.error.as_deref(),
        Some("could not fetch https://anchor.example/.well-known/stellar.toml: HTTP 404")
    );
}

#[tokio::test]
async fn unreachable_anchor() {
    // Bind a port, then close it: connections to it are refused.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let closed = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    let fetcher = ReqwestFetcher::new(Duration::from_secs(5)).unwrap();

    let resp = fetcher.get(&format!("{closed}/x")).await;

    assert_eq!(resp.status, 0);
    assert!(resp.body.is_empty());
    assert!(resp.error.is_some());
}

#[tokio::test]
async fn server_error_is_down() {
    let anchor = MockAnchor::start().await;
    anchor.toml().await;
    anchor.sep10_ok().await;
    anchor
        .route("/sep24/info", ResponseTemplate::new(503))
        .await;
    anchor.sep38_ok().await;

    let r = anchor.probe().await;

    assert_eq!(check(&r, "sep24").status, EndpointStatus::Down);
    assert_eq!(check(&r, "sep24").http_status, 503);
    assert!(!r.healthy());
}

#[tokio::test]
async fn auth_required() {
    let anchor = MockAnchor::start().await;
    anchor.toml().await;
    anchor.sep10_ok().await;
    anchor.sep24_ok().await;
    anchor
        .route("/sep38/info", ResponseTemplate::new(401))
        .await;

    let r = anchor.probe().await;

    assert_eq!(check(&r, "sep38").status, EndpointStatus::AuthRequired);
}

#[tokio::test]
async fn non_json_info_is_invalid() {
    let anchor = MockAnchor::start().await;
    anchor.toml().await;
    anchor.sep10_ok().await;
    anchor
        .route(
            "/sep24/info",
            ResponseTemplate::new(200).set_body_string("<html>"),
        )
        .await;
    anchor.sep38_ok().await;

    let r = anchor.probe().await;

    assert_eq!(check(&r, "sep24").status, EndpointStatus::Invalid);
    assert_eq!(
        check(&r, "sep24").detail.as_deref(),
        Some("/info did not return a JSON object")
    );
}

#[tokio::test]
async fn sep10_passphrase_mismatch_is_invalid() {
    let anchor = MockAnchor::start().await;
    anchor.toml().await;
    anchor
        .sep10(json!({
            "transaction": "AAAA",
            "network_passphrase": "Public Global Stellar Network ; September 2015",
        }))
        .await;
    anchor.sep24_ok().await;
    anchor.sep38_ok().await;

    let r = anchor.probe().await;

    assert_eq!(check(&r, "sep10").status, EndpointStatus::Invalid);
}

#[tokio::test]
async fn sep10_without_transaction_is_invalid() {
    let anchor = MockAnchor::start().await;
    anchor.toml().await;
    anchor
        .sep10(json!({"network_passphrase": PASSPHRASE}))
        .await;
    anchor.sep24_ok().await;
    anchor.sep38_ok().await;

    let r = anchor.probe().await;

    assert_eq!(check(&r, "sep10").status, EndpointStatus::Invalid);
}

#[tokio::test]
async fn report_serializes_to_the_documented_shape() {
    let anchor = MockAnchor::start().await;
    anchor.toml().await;
    anchor.sep10_ok().await;
    anchor.sep24_ok().await;
    anchor
        .route("/sep38/info", ResponseTemplate::new(401))
        .await;

    let value = serde_json::to_value(anchor.probe().await).unwrap();

    assert_eq!(value["domain"], DOMAIN);
    assert_eq!(value["toml_ok"], true);
    assert_eq!(value["error"], Value::Null);
    assert_eq!(value["checks"][2]["sep"], "sep38");
    assert_eq!(value["checks"][2]["status"], "auth_required");
    assert_eq!(value["checks"][2]["http_status"], 401);
    assert_eq!(
        value["assets"]["USDC"],
        json!(["sep24:deposit", "sep24:withdraw"])
    );
    assert!(value["checked_at"].as_str().unwrap().ends_with("+00:00"));
}
