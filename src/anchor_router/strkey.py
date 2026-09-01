"""Minimal Stellar StrKey encoding (public keys only), stdlib-only.

Used to build a throwaway account ID for probing SEP-10 challenge endpoints.
"""

import base64
import os

_VERSION_ACCOUNT_ID = 6 << 3  # 'G'


def _crc16_xmodem(data: bytes) -> int:
    crc = 0
    for byte in data:
        crc ^= byte << 8
        for _ in range(8):
            crc = ((crc << 1) ^ 0x1021) if crc & 0x8000 else (crc << 1)
            crc &= 0xFFFF
    return crc


def encode_account_id(raw: bytes) -> str:
    if len(raw) != 32:
        raise ValueError("ed25519 public key must be 32 bytes")
    payload = bytes([_VERSION_ACCOUNT_ID]) + raw
    checksum = _crc16_xmodem(payload).to_bytes(2, "little")
    return base64.b32encode(payload + checksum).decode("ascii")


def random_account_id() -> str:
    return encode_account_id(os.urandom(32))
