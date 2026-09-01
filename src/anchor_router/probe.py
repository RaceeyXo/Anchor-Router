"""Probe an anchor's live SEP endpoints and report what actually works."""

from __future__ import annotations

import json
import urllib.parse
from dataclasses import dataclass, field
from datetime import datetime, timezone

from .http import Fetcher, Response
from .strkey import random_account_id
from .toml import StellarToml, TomlError, fetch_toml

UP = "up"
AUTH_REQUIRED = "auth_required"  # reachable, but /info needs a SEP-10 token
DOWN = "down"
INVALID = "invalid"  # responded 2xx but the body is not what the SEP specifies


@dataclass
class EndpointCheck:
    sep: str
    url: str
    status: str
    http_status: int
    latency_ms: float
    detail: str | None = None


@dataclass
class AnchorReport:
    domain: str
    checked_at: str
    toml_ok: bool
    org_name: str | None = None
    network_passphrase: str | None = None
    checks: list[EndpointCheck] = field(default_factory=list)
    # asset code -> sorted list of capabilities, e.g. {"USDC": ["sep24:deposit"]}
    assets: dict[str, list[str]] = field(default_factory=dict)
    error: str | None = None


def _classify(resp: Response) -> str:
    if resp.status == 0 or resp.status >= 500:
        return DOWN
    if resp.status in (401, 403):
        return AUTH_REQUIRED
    if 200 <= resp.status < 300:
        return UP
    return DOWN


def _json(resp: Response) -> dict | None:
    try:
        data = json.loads(resp.body)
    except ValueError:
        return None
    return data if isinstance(data, dict) else None


def _add(assets: dict[str, set[str]], code: str, cap: str) -> None:
    assets.setdefault(code, set()).add(cap)


def _check_sep10(url: str, toml: StellarToml, fetcher: Fetcher) -> EndpointCheck:
    query = urllib.parse.urlencode({"account": random_account_id()})
    resp = fetcher.get(f"{url}?{query}")
    status = _classify(resp)
    detail = resp.error
    if status == UP:
        body = _json(resp)
        if not body or "transaction" not in body:
            status, detail = INVALID, "no challenge transaction in response"
        elif (
            toml.network_passphrase
            and body.get("network_passphrase")
            and body["network_passphrase"] != toml.network_passphrase
        ):
            status, detail = INVALID, "network_passphrase differs from stellar.toml"
    return EndpointCheck("sep10", url, status, resp.status, resp.latency_ms, detail)


def _check_info(
    sep: str, url: str, fetcher: Fetcher, assets: dict[str, set[str]]
) -> EndpointCheck:
    resp = fetcher.get(f"{url}/info")
    status = _classify(resp)
    detail = resp.error
    if status == UP:
        body = _json(resp)
        if body is None:
            status, detail = INVALID, "/info did not return a JSON object"
        else:
            _collect_assets(sep, body, assets)
    return EndpointCheck(sep, url, status, resp.status, resp.latency_ms, detail)


def _collect_assets(sep: str, info: dict, assets: dict[str, set[str]]) -> None:
    if sep in ("sep6", "sep24"):
        for direction in ("deposit", "withdraw"):
            for code, cfg in (info.get(direction) or {}).items():
                if isinstance(cfg, dict) and cfg.get("enabled"):
                    _add(assets, code, f"{sep}:{direction}")
    elif sep == "sep31":
        for code, cfg in (info.get("receive") or {}).items():
            if isinstance(cfg, dict) and cfg.get("enabled", True):
                _add(assets, code, "sep31:receive")
    elif sep == "sep38":
        for entry in info.get("assets") or []:
            if isinstance(entry, dict) and entry.get("asset"):
                # "stellar:USDC:G..." -> USDC, "iso4217:BRL" -> BRL
                code = entry["asset"].split(":")[1]
                _add(assets, code, "sep38:quote")


def probe_anchor(domain: str, fetcher: Fetcher) -> AnchorReport:
    now = datetime.now(timezone.utc).isoformat(timespec="seconds")
    try:
        toml = fetch_toml(domain, fetcher)
    except TomlError as e:
        return AnchorReport(domain=domain, checked_at=now, toml_ok=False, error=str(e))

    assets: dict[str, set[str]] = {}
    checks: list[EndpointCheck] = []
    for sep, url in sorted(toml.endpoints.items()):
        if sep == "sep10":
            checks.append(_check_sep10(url, toml, fetcher))
        elif sep == "sep12":
            continue  # SEP-12 has no unauthenticated endpoint worth probing
        else:
            checks.append(_check_info(sep, url, fetcher, assets))

    return AnchorReport(
        domain=domain,
        checked_at=now,
        toml_ok=True,
        org_name=toml.org_name,
        network_passphrase=toml.network_passphrase,
        checks=checks,
        assets={code: sorted(caps) for code, caps in sorted(assets.items())},
    )
