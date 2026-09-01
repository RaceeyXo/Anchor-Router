"""Tiny HTTP layer. Swappable so tests never touch the network."""

from __future__ import annotations

import time
import urllib.error
import urllib.request
from dataclasses import dataclass
from typing import Protocol

USER_AGENT = "anchor-router/0.1 (+https://github.com/RaceeyXo/anchor-router)"


@dataclass
class Response:
    status: int  # 0 means the request never got a response
    body: str
    latency_ms: float
    error: str | None = None


class Fetcher(Protocol):
    def get(self, url: str) -> Response: ...


class UrllibFetcher:
    def __init__(self, timeout: float = 10.0):
        self.timeout = timeout

    def get(self, url: str) -> Response:
        req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
        start = time.perf_counter()
        try:
            with urllib.request.urlopen(req, timeout=self.timeout) as resp:
                body = resp.read().decode("utf-8", errors="replace")
                return Response(resp.status, body, _ms(start))
        except urllib.error.HTTPError as e:
            body = e.read().decode("utf-8", errors="replace")
            return Response(e.code, body, _ms(start))
        except Exception as e:  # DNS, TLS, timeout, refused...
            return Response(0, "", _ms(start), error=f"{type(e).__name__}: {e}")


def _ms(start: float) -> float:
    return round((time.perf_counter() - start) * 1000, 1)
