# anchor-router

Wallets that want to move money on and off Stellar usually hard-code one or two
anchors. When an anchor's endpoint goes down, drops an asset, or never worked for
a given currency, users find out at the moment they try to cash out.

anchor-router checks anchors the way a wallet would use them: it reads each
anchor's `stellar.toml` (SEP-1), calls the live SEP endpoints, and reports which
ones respond and which assets they actually support.

## Status

Early. What works today:

- `anchor-router probe <domain>` reads the `stellar.toml` and checks
  SEP-10 (requests a real challenge and checks its network passphrase),
  SEP-6, SEP-24, SEP-31 and SEP-38 (`/info`).
- It lists enabled assets per capability (`sep24:deposit`, `sep38:quote`, ...).
- Written in Rust. Endpoints of one anchor are probed concurrently.

Not built yet: quote comparison, routing, a hosted API. Nothing here moves funds.

## Usage

```bash
cargo install --path .
anchor-router probe testanchor.stellar.org
anchor-router probe testanchor.stellar.org --json
```

Exit code is 0 when every advertised endpoint is up, 1 otherwise, so it works in
cron jobs and CI.

Endpoint states: `up`, `auth_required` (reachable but `/info` needs a SEP-10
token), `invalid` (answered, but not in the shape the SEP specifies), `down`.

## Development

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Tests run against a local mock server and never touch the real network.

## License

Apache-2.0
