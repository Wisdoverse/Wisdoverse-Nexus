"""Measure PostgreSQL room pages through two release gateways over loopback HTTP."""

import argparse
import asyncio
from contextlib import ExitStack, closing
import csv
from http.client import HTTPConnection
import json
import os
from pathlib import Path
import secrets
import signal
import sys
import tempfile
import time

from m3_agent_gateway import Database, Gateway, Model, SmokeError, digest
from smoke_support import token

FIXTURE = Path(__file__).with_name("room_page_fixture.sql")
READER_ROOMS = (1, 2048)
CASES = (("owner", 1, 0), ("owner", 1, 2047), ("owner", 1, 2048),
         ("owner", 100, 0), ("owner", 1000, 0), ("reader", 1, 0))


class IdleModel(Model):
    def verify_request(self, request, client_address):
        with self.lock:
            self.errors += 1
        return False


def expected_page(caller, limit, offset, invitations):
    visible = range(1, 2049) if caller == "owner" else READER_ROOMS
    rooms = [{"id": f"r{i:04d}", "name": f"Room {i}", "member_count": invitations + int(i in READER_ROOMS)}
             for i in visible[offset:offset + limit]]
    return {"rooms": rooms, "total": len(visible)}


def measure(port, secret, pair, order, version, binary_digest, invitations):
    with closing(HTTPConnection("127.0.0.1", port, timeout=5)) as http:
        http.connect()
        connection = http.sock
        for caller, limit, offset in CASES:
            path = f"/v1/rooms?limit={limit}&offset={offset}"
            headers = {"Authorization": f"Bearer {token(secret, caller)}"}
            expected = expected_page(caller, limit, offset, invitations)
            case = f"Pair {pair} {version} {caller} {path}"
            print(case, file=sys.stderr, flush=True)
            for request in range(1, 13):
                try:
                    started = time.perf_counter_ns()
                    http.request("GET", path, headers=headers)
                    response = http.getresponse()
                    payload = response.read()
                    elapsed = time.perf_counter_ns() - started
                    if response.status != 200:
                        raise SmokeError(f"Expected HTTP 200, got {response.status}")
                    if http.sock is not connection:
                        raise SmokeError("The HTTP keep-alive connection changed")
                    if json.loads(payload) != expected:
                        raise SmokeError("The room page differs from the fixture")
                except Exception as error:
                    reason = str(error) if isinstance(error, SmokeError) else type(error).__name__
                    raise SmokeError(f"{case} request {request}/12. {reason}") from None
                if request > 2:
                    yield pair, order, version, caller, limit, offset, request - 2, elapsed, binary_digest, invitations


def compare(binaries, invitations):
    digests = {name: digest(path) for name, path in binaries.items()}
    if digests["old"] == digests["candidate"]:
        raise SmokeError("The gateway binaries are identical. Build each revision in a separate target directory.")
    secret = secrets.token_hex(32)
    samples = []
    with ExitStack() as stack:
        directory = stack.enter_context(tempfile.TemporaryDirectory())
        model = IdleModel()
        stack.callback(model.close)
        database = Database()
        stack.callback(database.remove)
        database.create()
        database.docker("update", "--cpus", "2", "--memory", "1g", "--memory-swap", "1g", database.container)
        for pair in range(1, 7):
            order = "AB" if pair % 2 else "BA"
            for version in binaries if order == "AB" else reversed(binaries):
                binary = binaries[version]
                gateway = Gateway(binary, directory, secret, model, database)
                with ExitStack() as trial:
                    trial.callback(gateway.stop)
                    asyncio.run(gateway.start())
                    if not samples:
                        receipt = database.execute("psql", "-qXAt", "-v", "ON_ERROR_STOP=1",
                                                   "-v", f"invitations={invitations}",
                                                   "-U", "nexis", "-d", "nexis", data=FIXTURE.read_bytes())
                        if receipt.strip() != f"2048|{2048 * invitations + 2}".encode():
                            raise SmokeError("Unexpected PostgreSQL fixture counts")
                    samples.extend(measure(gateway.port, secret, pair, order, version, digests[version], invitations))
    if model.errors:
        raise SmokeError("The provider received an unexpected connection")
    return samples


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("old", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--invitations", type=int, choices=(0, 1, 128), default=128,
                        help="Synthetic invitations per room (default: %(default)s)")
    args = parser.parse_args()
    binaries = {"old": args.old.resolve(), "candidate": args.candidate.resolve()}
    if not __debug__:
        parser.error("The smoke helpers require assertions")
    for name, path in binaries.items():
        if not path.is_file() or not os.access(path, os.X_OK):
            parser.error(f"The {name} gateway must be an executable file")
    try:
        samples = compare(binaries, args.invitations)
    except SmokeError as error:
        parser.exit(1, f"{error}\n")
    except AssertionError:
        parser.exit(1, "The gateway or fixture failed. Check both persistence-sqlx builds.\n")
    except (Exception, KeyboardInterrupt) as error:
        parser.exit(1, f"Room page benchmark stopped. {type(error).__name__}\n")
    output = csv.writer(sys.stdout, lineterminator="\n")
    output.writerow(("pair", "order", "version", "caller", "limit", "offset", "sample", "ns", "digest", "invitations"))
    output.writerows(samples)


if __name__ == "__main__":
    signal.signal(signal.SIGTERM, signal.default_int_handler)
    main()
