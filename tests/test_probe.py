import json
import unittest
from pathlib import Path

from anchor_router.http import Response
from anchor_router.probe import AUTH_REQUIRED, DOWN, INVALID, UP, probe_anchor
from anchor_router.strkey import encode_account_id, random_account_id
from anchor_router.toml import parse_toml

FIXTURES = Path(__file__).parent / "fixtures"
TOML = (FIXTURES / "stellar.toml").read_text()
PASSPHRASE = "Test SDF Network ; September 2015"

SEP24_INFO = {
    "deposit": {"USDC": {"enabled": True}, "EURC": {"enabled": False}},
    "withdraw": {"USDC": {"enabled": True}},
}
SEP38_INFO = {"assets": [{"asset": "stellar:USDC:GABC"}, {"asset": "iso4217:BRL"}]}


class FakeFetcher:
    """Maps URL prefixes to canned responses; records every URL requested."""

    def __init__(self, routes):
        self.routes = routes
        self.requested = []

    def get(self, url):
        self.requested.append(url)
        for prefix, (status, body) in self.routes.items():
            if url.startswith(prefix):
                text = body if isinstance(body, str) else json.dumps(body)
                return Response(status, text, 12.0)
        return Response(0, "", 5.0, error="ConnectionRefused")


def healthy_routes(**overrides):
    routes = {
        "https://anchor.example/.well-known/stellar.toml": (200, TOML),
        "https://anchor.example/auth?account=": (
            200,
            {"transaction": "AAAA", "network_passphrase": PASSPHRASE},
        ),
        "https://anchor.example/sep24/info": (200, SEP24_INFO),
        "https://anchor.example/sep38/info": (200, SEP38_INFO),
    }
    routes.update(overrides)
    return routes


def check(report, sep):
    return next(c for c in report.checks if c.sep == sep)


class StrKeyTest(unittest.TestCase):
    def test_known_vector(self):
        self.assertEqual(
            encode_account_id(bytes(32)),
            "GAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAWHF",
        )

    def test_random_is_valid_shape(self):
        key = random_account_id()
        self.assertEqual(len(key), 56)
        self.assertTrue(key.startswith("G"))


class TomlTest(unittest.TestCase):
    def test_parses_endpoints_and_strips_trailing_slash(self):
        t = parse_toml("anchor.example", TOML)
        self.assertEqual(t.org_name, "Example Anchor")
        self.assertEqual(t.endpoints["sep24"], "https://anchor.example/sep24")
        self.assertEqual(set(t.endpoints), {"sep10", "sep12", "sep24", "sep38"})
        self.assertEqual(t.currencies[0].code, "USDC")


class ProbeTest(unittest.TestCase):
    def test_healthy_anchor(self):
        f = FakeFetcher(healthy_routes())
        r = probe_anchor("anchor.example", f)
        self.assertTrue(r.toml_ok)
        self.assertEqual({c.sep: c.status for c in r.checks},
                         {"sep10": UP, "sep24": UP, "sep38": UP})
        self.assertEqual(r.assets["USDC"],
                         ["sep24:deposit", "sep24:withdraw", "sep38:quote"])
        self.assertEqual(r.assets["BRL"], ["sep38:quote"])
        self.assertNotIn("EURC", r.assets)  # disabled assets are not advertised
        self.assertFalse(any("/kyc" in u for u in f.requested))

    def test_missing_toml(self):
        r = probe_anchor("anchor.example", FakeFetcher({}))
        self.assertFalse(r.toml_ok)
        self.assertIn("ConnectionRefused", r.error)

    def test_server_error_is_down(self):
        f = FakeFetcher(healthy_routes(**{"https://anchor.example/sep24/info": (503, "")}))
        self.assertEqual(check(probe_anchor("anchor.example", f), "sep24").status, DOWN)

    def test_auth_required(self):
        f = FakeFetcher(healthy_routes(**{"https://anchor.example/sep38/info": (401, "")}))
        self.assertEqual(check(probe_anchor("anchor.example", f), "sep38").status, AUTH_REQUIRED)

    def test_non_json_info_is_invalid(self):
        f = FakeFetcher(healthy_routes(**{"https://anchor.example/sep24/info": (200, "<html>")}))
        self.assertEqual(check(probe_anchor("anchor.example", f), "sep24").status, INVALID)

    def test_sep10_passphrase_mismatch_is_invalid(self):
        bad = {"transaction": "AAAA", "network_passphrase": "Public Global Stellar Network ; September 2015"}
        f = FakeFetcher(healthy_routes(**{"https://anchor.example/auth?account=": (200, bad)}))
        self.assertEqual(check(probe_anchor("anchor.example", f), "sep10").status, INVALID)


if __name__ == "__main__":
    unittest.main()
