"""anchor-router probe <domain> [<domain> ...] [--json]"""

from __future__ import annotations

import argparse
import json
import sys
from dataclasses import asdict

from .http import UrllibFetcher
from .probe import UP, AnchorReport, probe_anchor


def _print_report(r: AnchorReport) -> None:
    print(f"\n{r.domain}  ({r.org_name or 'unknown org'})  checked {r.checked_at}")
    if not r.toml_ok:
        print(f"  stellar.toml: FAILED  {r.error}")
        return
    print(f"  network: {r.network_passphrase or 'not declared'}")
    for c in r.checks:
        mark = "ok " if c.status == UP else "!! "
        extra = f"  {c.detail}" if c.detail else ""
        print(f"  {mark}{c.sep:<6} {c.status:<13} {c.latency_ms:>7.0f} ms  {c.url}{extra}")
    if r.assets:
        print("  assets:")
        for code, caps in r.assets.items():
            print(f"    {code:<8} {', '.join(caps)}")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="anchor-router")
    sub = parser.add_subparsers(dest="cmd", required=True)
    p = sub.add_parser("probe", help="check an anchor's stellar.toml and live SEP endpoints")
    p.add_argument("domains", nargs="+", help="anchor home domain, e.g. testanchor.stellar.org")
    p.add_argument("--json", action="store_true", help="print machine-readable JSON")
    p.add_argument("--timeout", type=float, default=10.0)
    args = parser.parse_args(argv)

    fetcher = UrllibFetcher(timeout=args.timeout)
    reports = [probe_anchor(d, fetcher) for d in args.domains]

    if args.json:
        json.dump([asdict(r) for r in reports], sys.stdout, indent=2)
        print()
    else:
        for r in reports:
            _print_report(r)

    healthy = all(r.toml_ok and all(c.status == UP for c in r.checks) for r in reports)
    return 0 if healthy else 1


if __name__ == "__main__":
    raise SystemExit(main())
