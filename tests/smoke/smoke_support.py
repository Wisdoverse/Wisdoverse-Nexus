"""Small standard-library helpers shared by gateway smoke checks."""
from __future__ import annotations

import base64
import hashlib
import hmac
import json
import socket
import time


def token(secret: str, member: str, **overrides) -> str:
    def encode(value: bytes) -> str:
        return base64.urlsafe_b64encode(value).rstrip(b"=").decode("ascii")

    claims = {"sub": member, "exp": int(time.time()) + 900, "iat": int(time.time()),
              "iss": "nexis", "aud": "nexis", "member_type": "human", **overrides}
    data = ".".join(encode(json.dumps(value, separators=(",", ":")).encode())
                    for value in [{"alg": "HS256", "typ": "JWT"}, claims])
    return f"{data}.{encode(hmac.new(secret.encode(), data.encode(), hashlib.sha256).digest())}"


def loopback_port() -> int:
    with socket.socket() as reserved:
        reserved.bind(("127.0.0.1", 0))
        return reserved.getsockname()[1]
