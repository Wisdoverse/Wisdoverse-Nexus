"""Small standard-library helpers shared by gateway smoke checks."""
from __future__ import annotations

import asyncio
import base64
from collections.abc import Iterable
from contextlib import suppress
import hashlib
import hmac
import json
import os
from pathlib import Path
import signal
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


def reset_smoke_artifacts(artifacts: Path, client_names: Iterable[str]) -> None:
    artifacts.mkdir(parents=True, exist_ok=True)
    for filename in ("summary.json", "gateway.log", *(f"{name}.log" for name in client_names)):
        (artifacts / filename).unlink(missing_ok=True)


def run_smoke(main) -> None:
    async def run():
        # A separate client process group does not receive the runner's SIGTERM.
        loop = asyncio.get_running_loop()
        loop.add_signal_handler(signal.SIGTERM, asyncio.current_task().cancel)
        try:
            await main()
        finally:
            loop.remove_signal_handler(signal.SIGTERM)

    asyncio.run(run())


async def run_client_smoke(
    name: str, command: list[str], *, cwd: Path, env: dict[str, str],
    artifacts: Path, credentials: tuple[str, ...], timeout: float,
) -> None:
    start = asyncio.create_task(asyncio.create_subprocess_exec(
        *command, cwd=cwd, env=env, stdout=asyncio.subprocess.PIPE,
        stderr=asyncio.subprocess.STDOUT, start_new_session=True,
    ))
    capture = None
    failure = None
    try:
        process = await asyncio.shield(start)
        capture = asyncio.create_task(process.communicate())
        output, _ = await asyncio.wait_for(asyncio.shield(capture), timeout)
    except (TimeoutError, asyncio.CancelledError) as error:
        # pnpm and Vitest can leave workers holding the output pipe.
        process = await start
        # The last worker may exit between cancellation and the signal.
        with suppress(ProcessLookupError):
            os.killpg(process.pid, signal.SIGKILL)
        output, _ = await (capture or process.communicate())
        if isinstance(error, asyncio.CancelledError):
            raise
        failure = f"{name} timed out after {timeout:g}s"
    text = output.decode(errors="replace")
    for credential in credentials:
        text = text.replace(credential, "[REDACTED]")
    if failure:
        text += f"\n{failure}\n"
    (artifacts / f"{name}.log").write_text(text)
    if failure or process.returncode:
        raise RuntimeError(failure or f"{name} failed; see its sanitized artifact log")
