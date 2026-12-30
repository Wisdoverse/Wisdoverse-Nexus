"""Upgrade a PostgreSQL room database from schema 5 to 6 and rehearse rollback."""

from __future__ import annotations

import asyncio
from contextlib import ExitStack, asynccontextmanager, contextmanager
import hashlib
import json
from pathlib import Path
import runpy
import secrets
import tempfile
import time
import traceback

import httpx

import m3_gateway as m

OLD = "707eb33800c7468a4c3604316fbc2a2b4954e770"
REPORT = m.ROOT / "artifacts/m3-upgrade/report.json"
MIGRATIONS = "crates/nexis-gateway/migrations"


def check_snapshot(project, version, original=None, extra=0) -> tuple[list[str], dict[str, int]]:
    counts = project.database_counts()
    assert counts == {
        **m.expected_counts(probe_messages=1 + extra),
        "schema_version": version,
    }, "Room snapshot counts differ"
    migrations = project.psql(
        "SELECT version, success, encode(checksum, 'hex') FROM _sqlx_migrations ORDER BY version"
    )
    assert [row.rsplit("|", 1)[0] for row in migrations] == [
        f"{number}|t" for number in range(1, version + 1)
    ], "Migration versions or success flags differ"
    checksums = migrations[:5]
    assert original is None or checksums == original, "Original migration checksums differ"

    agent_tables = project.psql(
        "SELECT count(*) FROM pg_tables WHERE schemaname = 'public' "
        "AND tablename IN ('agent_runs', 'agent_run_sources')"
    )
    assert agent_tables == (["2"] if version >= 6 else ["0"]), "Agent table count differs"
    if version >= 6:
        assert project.psql(
            "SELECT (SELECT count(*) FROM public.agent_runs), "
            "(SELECT count(*) FROM public.agent_run_sources)"
        ) == ["0|0"], "Agent tables contain rows"
    return checksums, counts


async def verify(fixture, http, address):
    await m.Fixture.verify_history(fixture, http)
    await m.Fixture.verify_access(fixture, http, address)
    await m.Fixture.verify_retries(fixture, http, address)
    await m.Fixture.verify_history(fixture, http)


def tagged_images(project, tag):
    return project.docker("image", "ls", "--format", "{{.Repository}}:{{.Tag}}", tag).decode().splitlines()


def remove_image(project, tag):
    if tag in tagged_images(project, tag):
        project.docker("image", "rm", tag)


@contextmanager
def database(project, dump=None, expected_image=None):
    for command in (("ps", "-aq"), ("volume", "ls", "-q"), ("network", "ls", "-q")):
        for selector in (f"name={project.project}", f"label=com.docker.compose.project={project.project}"):
            assert not project.docker(*command, "--filter", selector).strip(), "Compose project already in use"
    try:
        project.start_database(dump)
        container = project.container("postgres")
        image = project.image_id("postgres")
        if expected_image is not None:
            assert image == expected_image, "PostgreSQL image differs from the source"
        yield container, image
    finally:
        project.down()


def start_gateway(project, image):
    project.run("up", "-d", "--no-deps", "--no-build", "--pull", "never", m.GATEWAY)
    assert project.image_id(m.GATEWAY) == image, "Gateway image differs from the build"


@asynccontextmanager
async def gateway_client(project):
    address = project.address()
    async with httpx.AsyncClient(base_url=f"http://{address}", trust_env=False, timeout=15) as http:
        await m.wait_ready(http)
        yield http, address


async def verify_schema_five_restore(project, image, original, fixture) -> dict[str, int]:
    check_snapshot(project, 5, original)
    start_gateway(project, image)
    async with gateway_client(project) as (http, address):
        await verify(fixture, http, address)
    _, counts = check_snapshot(project, 5, original)
    return counts


async def exercise(report, temporary):
    identity = m.source_identity()
    assert not identity["dirty"], "Use a clean committed source tree"
    current = identity["commit_sha"]
    migrations = m.git("ls-tree", "-r", "--name-only", OLD, "--", MIGRATIONS).decode().splitlines()
    assert len(migrations) == 5, "Historical source must contain five migrations"
    for path in ["docker-compose.m3.yml", *migrations]:
        assert m.git("show", f"{OLD}:{path}") == m.git("show", f"{current}:{path}"), (
            f"Historical source differs at {path}")

    name = f"nexis-m3-upgrade-{secrets.token_hex(8)}"
    env = m.fixture_environment()
    old_override, new_override = temporary / "old.json", temporary / "new.json"
    old_tag, new_tag = f"{name}-gateway:old", f"{name}-gateway:new"
    m.write_override(old_override, old_tag)
    m.write_override(new_override, new_tag)
    source = m.Compose(f"{name}-source", old_override, env)
    copy = m.Compose(f"{name}-copy", old_override, env)
    upgraded = m.Compose(copy.project, new_override, env)
    rollback = m.Compose(f"{name}-rollback", old_override, env)
    report["docker"] = source.docker("version", "--format", "{{.Server.Version}}").decode().strip()
    report["compose"] = source.docker("compose", "version", "--short").decode().strip()
    report["gateway_builds"] = {}

    with ExitStack() as cleanup:
        for label, revision, tag in (("old", OLD, old_tag), ("current", current, new_tag)):
            report["stage"] = f"Build the {label} gateway"
            assert not tagged_images(source, tag), "Gateway tag already exists"
            cleanup.callback(remove_image, source, tag)
            source.docker("build", "--file", "docker/Dockerfile.gateway", "--tag", tag,
                          "--build-arg", "CARGO_FEATURES=persistence-sqlx", "-", timeout=45 * 60,
                          data=m.git("archive", revision, "Cargo.toml", "Cargo.lock", "crates", "docker"))
            report["gateway_builds"][label] = {
                "commit_sha": revision,
                "cargo_lock_sha256": hashlib.sha256(m.git("show", f"{revision}:Cargo.lock")).hexdigest(),
                "image_id": source.docker("image", "inspect", "--format", "{{.Id}}", tag).decode().strip(),
            }
        old_image = report["gateway_builds"]["old"]["image_id"]
        new_image = report["gateway_builds"]["current"]["image_id"]
        assert old_image != new_image, "Gateway builds must differ"

        report["stage"] = "Seed and back up the source database"
        legacy = temporary / "historical_fixture.py"
        legacy.write_bytes(m.git("show", f"{OLD}:tests/smoke/m3_gateway.py"))
        fixture = runpy.run_path(str(legacy))["Fixture"](env["JWT_SECRET"])
        owner = fixture.tokens["owner"]
        with database(source) as (_, postgres_image):
            report["postgres"] = {"image_id": postgres_image, "version": source.psql("SHOW server_version")[0]}
            assert report["postgres"]["version"].startswith("16."), "Expected PostgreSQL 16"
            start_gateway(source, old_image)
            await fixture.seed(source, {"results": []})
            assert source.image_id(m.GATEWAY) == old_image
            async with gateway_client(source) as (http, _):
                probe = await m.create_room(http, owner, "Upgrade probe")
                before = await m.write(http, owner, {"roomId": probe, "text": "Before upgrade"})
                fixture.history[probe] = [before]
            original, report["source_counts"] = check_snapshot(source, 5)
            dump, report["backup"] = source.snapshot(temporary / "rooms.dump")

        report["stage"] = "Restore and verify the copy on schema 5"
        with database(copy, dump=dump, expected_image=postgres_image) as (postgres, _):
            counts = await verify_schema_five_restore(copy, old_image, original, fixture)
            m.mark(report, "Schema 5 copy preserved the acknowledged snapshot", counts=counts)

            report["stage"] = "Upgrade the same database to schema 6"
            started_at, start = m.now(), time.monotonic()
            copy.run("stop", "--timeout", "5", m.GATEWAY)
            copy.run("rm", "-f", m.GATEWAY)
            removed_seconds = m.elapsed(start)
            start_gateway(upgraded, new_image)
            assert upgraded.container("postgres") == postgres, "Upgrade replaced the PostgreSQL container"
            async with gateway_client(upgraded) as (http, address):
                await verify(fixture, http, address)
                _, before_write = check_snapshot(upgraded, 6, original)
                report["upgrade"] = {
                    "started_at": started_at, "verified_at": m.now(), "seconds": m.elapsed(start),
                    "old_gateway_removal_seconds": removed_seconds,
                }
                after = await m.write(http, owner, {"roomId": probe, "text": "After upgrade"})
                assert after["id"] != before["id"]
                assert await fixture.read_history(http, probe) == [before, after], "Upgrade probe order differs"
            _, counts = check_snapshot(upgraded, 6, original, extra=1)
            m.mark(report, "Schema 6 preserved the snapshot and accepted one new probe message",
                   before_write=before_write, counts=counts)

            report["stage"] = "Remove the upgraded project"
            started_at, start = m.now(), time.monotonic()
        removed_seconds = m.elapsed(start)

        report["stage"] = "Restore and verify rollback on schema 5"
        with database(rollback, dump=dump, expected_image=postgres_image):
            counts = await verify_schema_five_restore(rollback, old_image, original, fixture)
            report["rollback"] = {
                "started_at": started_at, "verified_at": m.now(), "seconds": m.elapsed(start),
                "upgraded_project_removal_seconds": removed_seconds, "unrestored_probe_messages": 1,
            }
            m.mark(report, "Schema 5 rollback restored the snapshot from the original backup", counts=counts)

        report["stage"] = "Verify the source and remove the build tags"
        assert m.source_identity() == identity, "Source changed during the rehearsal"


def main() -> int:
    report = {"started_at": m.now(), "stage": "Check committed sources", "passed": False, "results": [],
              "scheduled_rpo": "NOT_RUN"}
    start = time.monotonic()
    try:
        if not __debug__:
            raise RuntimeError("Run the upgrade rehearsal with Python assertions enabled")
        with tempfile.TemporaryDirectory(prefix="nexis-m3-upgrade-") as temporary:
            asyncio.run(exercise(report, Path(temporary)))
        report.pop("stage")
        report["passed"] = True
    except Exception as error:
        site = traceback.extract_tb(error.__traceback__)[-1]
        report["failure"] = {"type": type(error).__name__, "file": Path(site.filename).name, "line": site.lineno}
    finally:
        report["elapsed_seconds"] = m.elapsed(start)
        REPORT.parent.mkdir(parents=True, exist_ok=True)
        REPORT.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(f"Upgrade rehearsal {'passed' if report['passed'] else 'failed'}. Read artifacts/m3-upgrade/report.json.")
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
