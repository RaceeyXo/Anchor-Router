//! anchor-router probe <domain> [<domain> ...] [--json] [--timeout 10]

use std::process::ExitCode;
use std::time::Duration;

use anchor_router::http::ReqwestFetcher;
use anchor_router::{probe_anchor, AnchorReport, EndpointStatus};
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "anchor-router", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Check an anchor's stellar.toml and live SEP endpoints
    Probe {
        /// Anchor home domain, e.g. testanchor.stellar.org
        #[arg(required = true)]
        domains: Vec<String>,
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
        /// Seconds to wait for each request
        #[arg(long, default_value_t = 10.0)]
        timeout: f64,
    },
}

fn print_report(r: &AnchorReport) {
    println!(
        "\n{}  ({})  checked {}",
        r.domain,
        r.org_name.as_deref().unwrap_or("unknown org"),
        r.checked_at
    );
    if !r.toml_ok {
        println!(
            "  stellar.toml: FAILED  {}",
            r.error.as_deref().unwrap_or("")
        );
        return;
    }
    println!(
        "  network: {}",
        r.network_passphrase.as_deref().unwrap_or("not declared")
    );
    for c in &r.checks {
        let mark = if c.status == EndpointStatus::Up {
            "ok "
        } else {
            "!! "
        };
        let extra = c
            .detail
            .as_ref()
            .map(|d| format!("  {d}"))
            .unwrap_or_default();
        println!(
            "  {mark}{:<6} {:<13} {:>7.0} ms  {}{extra}",
            c.sep,
            c.status.as_str(),
            c.latency_ms,
            c.url
        );
    }
    if !r.assets.is_empty() {
        println!("  assets:");
        for (code, caps) in &r.assets {
            println!("    {code:<8} {}", caps.join(", "));
        }
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let Command::Probe {
        domains,
        json,
        timeout,
    } = Cli::parse().command;

    let timeout = match Duration::try_from_secs_f64(timeout) {
        Ok(timeout) => timeout,
        Err(e) => {
            eprintln!("error: invalid --timeout: {e}");
            return ExitCode::from(2);
        }
    };
    let fetcher = match ReqwestFetcher::new(timeout) {
        Ok(fetcher) => fetcher,
        Err(e) => {
            eprintln!("error: could not set up the HTTP client: {e}");
            return ExitCode::from(2);
        }
    };

    let mut reports = Vec::with_capacity(domains.len());
    for domain in &domains {
        reports.push(probe_anchor(domain, &fetcher).await);
    }

    if json {
        match serde_json::to_string_pretty(&reports) {
            Ok(text) => println!("{text}"),
            Err(e) => {
                eprintln!("error: could not encode the report: {e}");
                return ExitCode::from(2);
            }
        }
    } else {
        reports.iter().for_each(print_report);
    }

    if reports.iter().all(AnchorReport::healthy) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
