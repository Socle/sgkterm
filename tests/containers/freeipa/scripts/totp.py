#!/usr/bin/env python3
"""Prints the current one-time code of omar (RFC 6238, SHA-1, 6 digits, 30 s)."""

import base64
import hashlib
import hmac
import struct
import time
from pathlib import Path

secret = Path("/data/sgkterm-otp-secret").read_text().strip()
key = base64.b32decode(secret + "=" * (-len(secret) % 8))
digest = hmac.new(key, struct.pack(">Q", int(time.time()) // 30), hashlib.sha1).digest()
offset = digest[-1] & 0x0F
number = struct.unpack(">I", digest[offset : offset + 4])[0] & 0x7FFFFFFF
print(f"{number % 1_000_000:06d}")
