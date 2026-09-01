"""SEP-1: fetch and parse an anchor's stellar.toml."""

from __future__ import annotations

import tomllib
from dataclasses import dataclass, field

from .http import Fetcher

# stellar.toml key -> the SEP it serves
SERVICE_KEYS = {
    "WEB_AUTH_ENDPOINT": "sep10",
    "TRANSFER_SERVER": "sep6",
    "KYC_SERVER": "sep12",
    "TRANSFER_SERVER_SEP0024": "sep24",
    "DIRECT_PAYMENT_SERVER": "sep31",
    "ANCHOR_QUOTE_SERVER": "sep38",
}


@dataclass
class Currency:
    code: str
    issuer: str | None
    status: str | None
    anchor_asset_type: str | None


@dataclass
class StellarToml:
    domain: str
    org_name: str | None
    network_passphrase: str | None
    signing_key: str | None
    endpoints: dict[str, str] = field(default_factory=dict)  # sep -> url
    currencies: list[Currency] = field(default_factory=list)


class TomlError(Exception):
    pass


def toml_url(domain: str) -> str:
    return f"https://{domain}/.well-known/stellar.toml"


def parse_toml(domain: str, text: str) -> StellarToml:
    try:
        data = tomllib.loads(text)
    except tomllib.TOMLDecodeError as e:
        raise TomlError(f"invalid stellar.toml: {e}") from e

    endpoints = {
        sep: str(data[key]).rstrip("/")
        for key, sep in SERVICE_KEYS.items()
        if data.get(key)
    }
    currencies = [
        Currency(
            code=c.get("code", "?"),
            issuer=c.get("issuer"),
            status=c.get("status"),
            anchor_asset_type=c.get("anchor_asset_type"),
        )
        for c in data.get("CURRENCIES", [])
        if isinstance(c, dict)
    ]
    return StellarToml(
        domain=domain,
        org_name=(data.get("DOCUMENTATION") or {}).get("ORG_NAME"),
        network_passphrase=data.get("NETWORK_PASSPHRASE"),
        signing_key=data.get("SIGNING_KEY"),
        endpoints=endpoints,
        currencies=currencies,
    )


def fetch_toml(domain: str, fetcher: Fetcher) -> StellarToml:
    resp = fetcher.get(toml_url(domain))
    if resp.status != 200:
        detail = resp.error or f"HTTP {resp.status}"
        raise TomlError(f"could not fetch {toml_url(domain)}: {detail}")
    return parse_toml(domain, resp.body)
