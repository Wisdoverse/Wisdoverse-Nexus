# PostgreSQL room recovery

The M3 evaluation profile runs one gateway and one PostgreSQL 16 instance.
It persists rooms, room owners, invitations, messages, reply references, and message retry keys.
The room application service owns these records and their migrations.
HTTP and WebSocket use the same application service.

## Start the evaluation deployment

Inject `JWT_SECRET` and `NEXIS_POSTGRES_PASSWORD` through the process environment.
Keep both secrets for subsequent restarts.
Use synthetic data in this profile.

```bash
docker compose -p nexis-eval -f docker-compose.m3.yml --profile m3 up --build --wait -d
curl --fail http://127.0.0.1:8080/ready
```

Compose publishes the gateway on host loopback port 8080. Set `NEXIS_M3_PORT` to select another port.
PostgreSQL uses a private network and a project-owned volume.
Use an externally signed JWT for the [room workflow](core-collaboration.md).
Stop the deployment with `docker compose -p nexis-eval -f docker-compose.m3.yml --profile m3 down`.
Keep the volume when restarting the deployment.

For a source build, enable the `persistence-sqlx` feature.
Set `NEXIS_ROOM_STORAGE=postgres` and `NEXIS_DATABASE_URL`.
Supply database credentials in the connection URL or through PostgreSQL client configuration.
The gateway connects and runs embedded, checksummed migrations before opening its listener.
`GET /health` checks the process. `GET /ready` queries PostgreSQL and returns 503 during an outage.
The default gateway uses memory. Changing profiles does not copy room data between them.

## What an acknowledgement means

The database commits the message and its optional retry key together with synchronous commit enabled.
The application broadcasts a new message after commit.
Clients can recover missed broadcasts from authenticated room history.
Use `clientMessageId` over HTTP or `client_message_id` over WebSocket to retry an unacknowledged request.
The 60-minute retry window survives gateway restarts.
Repeating the same sender, room, key, text and reply returns the original message ID.
Changing the request content returns a conflict. The ledger admits up to 10,000 active keys.

The profile accepts single-tenant credentials. It rejects tenant-scoped credentials.
Leave `NEXIS_ENCRYPTION_KEY` unset and `NEXIS_ENCRYPTION_ENABLED` disabled.
The gateway stores new message content as UTF-8 bytes. Protect the database volume and backup archives as plaintext application data.
The base Compose file disables the assistant. WebSocket subscriptions and presence are process-local. Migration 0006 adds agent run storage, and an opt-in override enables the provider.
Search, external indexes, application-layer message encryption and multi-replica delivery are outside this profile.

## Enable the durable room assistant

Supply `OPENAI_API_BASE`, `OPENAI_DEFAULT_MODEL` and `OPENAI_API_KEY` in addition to the evaluation secrets. Configure a provider reachable from the gateway container. The provider URL requires HTTPS except on loopback inside the gateway’s network namespace.

```bash
docker compose -p nexis-eval -f docker-compose.m3.yml -f docker-compose.m3-agent.yml --profile m3 up --build --wait -d
```

The gateway acquires a PostgreSQL writer lock before serving provider traffic. Use one writer. The run ID, retry record, source references and initial event commit before the client receives 202. A restart preserves terminal results and marks interrupted work `failed` with `AGENT_INTERRUPTED`. Recovery and retry read the stored result. Stop this deployment with the same Compose files and project name followed by `--profile m3 down`.

Terminal run state remains readable for one hour. Room deletion or member erasure removes the corresponding answers, events and retry records. A backup can contain answer text and events as well as room content. If you restore an older snapshot, [reconcile subsequent erasures](#reconcile-confirmed-erasures) before opening access. [Room assistant API](room-agent.md)

## Migrate an evaluation database

Back up the source database before upgrade. Rehearse the migration on a separate copy.
The migration retains existing plaintext message IDs, authors, references, memberships and content.
For legacy history, the gateway orders rows by creation time and then ID.
Existing messages have no recoverable client retry key.
If the database contains legacy messages, establish that its contents came from unencrypted room storage.
Then set `NEXIS_POSTGRES_LEGACY_PLAINTEXT=1` for the migration.
Remove the setting after successful migration.
Keep tenant-labelled, encrypted, or unclassified data on its original storage profile.
Inspect incompatible references and migration checksums on the backup copy if startup fails.

## Back up and restore

On the Linux Compose host, create a private backup directory on a separate volume.
Use Bash, `flock`, and the GNU coreutils on the Compose host.
Pass the running Compose project name and the archive path to the backup command.
Provide the source profile's environment to the scheduler.

```bash
bash scripts/m3_backup.sh nexis-eval /var/backups/nexis/rooms.dump
```

Use this entry in the operator's crontab to run a backup every six hours.
Replace the paths with the absolute paths for the source deployment.

```text
0 */6 * * * COMPOSE_ENV_FILES=/etc/nexis/m3.env /opt/nexis/scripts/m3_backup.sh nexis-eval /var/backups/nexis/rooms.dump
```

The command stages a private archive in the destination directory.
It synchronizes the staged file, publishes it with an atomic rename, and synchronizes the directory.
A successful exit confirms both synchronization requests.
A failure before publication preserves the previous archive.

If directory synchronization fails, the command returns a nonzero status. The new archive can already be visible.
Inspect the destination after this failure. Retry the backup after you resolve the storage error.
Power-loss durability depends on the destination filesystem and device.

The directory lock permits one backup command at a time in each destination directory.
Use the command's exit status and archive age to monitor scheduled attempts.
Select an interval that allows retries within the recovery point target.

Restore into a **new, empty Compose project**. Choose an unused project name and port.
Start only PostgreSQL before loading the archive. Use the same gateway revision for the first verification.

```bash
export NEXIS_M3_PORT=8081
docker compose -p nexis-restore -f docker-compose.m3.yml --profile m3 up --wait -d postgres
docker compose -p nexis-restore -f docker-compose.m3.yml --profile m3 exec -T postgres \
  pg_restore -U nexis -d nexis --single-transaction --exit-on-error --no-owner --no-privileges < /var/backups/nexis/rooms.dump
docker compose -p nexis-restore -f docker-compose.m3.yml --profile m3 up --build --wait -d
```

Verify room access, message IDs, ordering, replies and retry acknowledgements with the client before resuming writes.
Use a matching pre-upgrade backup and gateway revision for rollback.
An older binary can lose compatibility with a newer schema.
The archive represents a consistent snapshot of the `nexis` database during `pg_dump`.
The storage engine can accept writes during the dump. Table writes committed after snapshot acquisition are outside the archive.
The archive can contain data deleted after that snapshot. [PostgreSQL 16 SQL dump](https://www.postgresql.org/docs/16/backup-dump.html)

Configure the schedule, retention, archive encryption and post-restore erasure reconciliation for the deployment.

## Reconcile confirmed erasures

Keep the restored gateway isolated from users and external providers.
An archive taken before an erasure can restore the affected content and previous room memberships.
Keep trusted confirmation records outside the database backup's failure domain.
Include the authenticated subject, confirmation time and scope in each record.
Protect the records and verify their provenance and coverage against the selected recovery point.

Apply each relevant confirmed erasure through the deployment's authorized recovery procedure.
Verify retained and erased content, room access, agent events and retry keys before opening access.
If you cannot verify which erasures apply, keep the restored gateway isolated.
The drill uses the existing self-erasure endpoint with synthetic identities and a separate local confirmation record.
Qualify production receipt completeness, integrity and the authorized replay procedure separately.

## Migrate an embedded Rust caller

The HTTP and WebSocket message shapes stay compatible with M1.
Custom Rust `RoomRepository` implementations must distinguish a committed write from a replay using `MessageWrite`.
Implement separate room metadata and history reads.
Apply the optional membership filter before counting or paging rooms.
Propagate repository errors from list, membership and export operations.
Embedded callers can select runtime storage through `router::try_build_runtime_routes().await`.
The synchronous router constructors select memory.

## Rehearse a room upgrade and rollback

Use a disposable Linux host with Docker Compose.
Run this optional rehearsal from the root of a clean, full Git clone.
The script runs the historical Python fixture on the host. Docker builds and runs both gateway revisions.
Keep the Python 3.12 environment outside the checkout because an untracked `.venv` fails the clean tree check.
If Docker has exhausted its address pools, use the [recovery drill subnet settings](#reproduce-the-recovery-drill).

The commands check the historical commit against `FETCH_HEAD`, install the pinned smoke dependencies and run the script with Python assertions enabled.

```bash
(
  set -e
  git fetch https://github.com/Wisdoverse/Wisdoverse-Nexus.git refs/pull/150/head
  git merge-base --is-ancestor 707eb33800c7468a4c3604316fbc2a2b4954e770 FETCH_HEAD
  venv=$(mktemp -d /tmp/nexis-upgrade.XXXXXXXX)
  trap 'rm -rf -- "$venv"' EXIT
  python3.12 -m venv "$venv"
  "$venv/bin/python" -m pip install -r tests/smoke/requirements.txt
  env -u PYTHONOPTIMIZE "$venv/bin/python" tests/smoke/m3_upgrade.py
)
```

The script verifies a restored schema 5 copy with the old gateway. The current gateway upgrades that same database to schema 6.
Rollback restores the original backup into a separate empty database for the old gateway.
The backup excludes the one probe message acknowledged after the upgrade.

The script prints the status and records timings and observed row counts in `artifacts/m3-upgrade/report.json`.
Compare `source_counts` with each scenario's `counts`. The upgrade scenario also records `before_write` for the extra probe.
Upgrade timing starts when the script stops the old gateway. Rollback timing starts when it removes the upgraded project.
Both intervals end after client and schema verification. The report marks `scheduled_rpo` as `NOT_RUN`.

## Reproduce the recovery drill

Use Docker Compose and Python 3.12 from the repository root.

```bash
python3.12 -m venv .venv
.venv/bin/python -m pip install -r tests/smoke/requirements.txt
NEXIS_SMOKE_PYTHON=.venv/bin/python bash scripts/m3_smoke.sh
```

The drill creates isolated projects with ephemeral credentials.
It kills the gateway after HTTP and WebSocket acknowledgements, restarts it, and exercises a separate database outage.
After restart, it retries both writes and checks the returned identities and absence of duplicate broadcasts.
It seeds ten rooms with 10,000 messages. It sends one probe message before the backup and another after publication.
It verifies that a backup failure preserves the archive, then removes the source project.
It restores into an empty database and checks the exact client histories, including the recovered prefix of the probe messages.

Read `artifacts/m3/report.json` for the tested source, image identities, row counts, and recovery measurements.
The recovery point objective (RPO) and recovery time objective (RTO) are deployment targets.
The drill measures the time from the last restored probe acknowledgement to simulated storage loss.
It also measures the time from simulated storage loss to successful client verification.
The drill uses a short synthetic interval. Measure the deployed backup schedule and retention separately.

If Docker has exhausted its default address pools, set `NEXIS_M3_EDGE_SUBNET` and `NEXIS_M3_STORAGE_SUBNET` to two unused, nonoverlapping CIDRs for the drill.

### Local result on 2026-11-29

Commit `707eb33800c7468a4c3604316fbc2a2b4954e770` passed one complete drill on Docker 29.10.0, Compose 5.8.0 and PostgreSQL 16.16 with schema version 5. The profile used one gateway, one tenant, synthetic plaintext messages and a disabled assistant.

| Observation | Measured result |
| --- | --- |
| Kill the gateway after acknowledgements | Exit 137, WebSocket disconnect 1006 and readiness restored in 2.910 s. All 3 acknowledged message effects were present in order, with zero duplicates. |
| Stop PostgreSQL | Readiness, room list, export and message write returned 503. Liveness returned 200. The gateway became ready 1.818 s after starting PostgreSQL. |
| Take a quiescent backup | 10 rooms and 10,000 client-acknowledged messages. The custom archive was 362,494 bytes and took 1.033 s to write. |
| Remove source storage and recover | A separate empty database restored 10 rooms, 10,000 messages, 10 owner relationships, 1 invitation and all 3 expected retry keys. Verifying client histories, permissions and replays took the total recovery time to **16.027 s**. |

The gateway image ID was `sha256:1f067a99ab80aa3c6789797f7e15d4ae091472c70cf050e50e18ba387ec69d68`.
The seed phase used a fixture-only limit of 20,000 HTTP requests per minute. Scheduled backup RPO was `NOT_RUN`. This room-only receipt covered schema version 5. The agent recovery drill uses schema version 6. Production storage, availability and horizontal delivery have separate gates.

## Reproduce agent recovery

Use the Python environment above and the repository Rust toolchain.

```bash
NEXIS_SMOKE_PYTHON=.venv/bin/python bash scripts/m3_agent_smoke.sh
```

The script builds the locked SQLx gateway and starts PostgreSQL 16 in Docker. After the streaming provider sends partial output, the script kills the gateway process. It restarts the gateway and checks completed, cancelled and interrupted runs, exclusive cursors and scoped retries. It also checks revocation, erasure, a database outage and restoration into a separate empty database. The report records provider dispatch counts, source and binary identities, restore time and cleanup in `artifacts/m3-agent/report.json`.

The drill restores both a post-erasure archive and an older archive in separate empty databases.
On the older restore, it checks that the synthetic author can see the archived message and derived run.
It reads a separately stored confirmation and applies the erasure twice.
The first replay removes the archived run and redacts its source message. The second reports zero affected items.
The drill checks retained content, access, cursors, retry keys and provider dispatch counts after each replay.

### Assistant recovery on commit `89e65b5d`

On 2026-11-29 the SQLx gateway passed six recovery scenarios against PostgreSQL 16.16. The independent streaming fixture counted one model dispatch for each of nine distinct invocations.

| Check | Local observation |
| --- | --- |
| Kill during a partial answer | An authenticated client verified all four earlier runs after 1.284 s. The interrupted run retained its partial answer and received one terminal event at cursor 5. |
| Stop PostgreSQL | Readiness, agent requests and member export returned 503. Liveness returned 200. Recovery checks passed 2.289 s after the database restarted. |
| Erase data and restore | Erasure removed 4 runs. Restoring the post-erasure backup into an empty database and verifying via clients took 11.799 s. The database contained 5 runs, 5 source links and zero erased retry keys. |
| Restart the Compose gateway | Readiness returned in 1.803 s. The original key returned the same run with zero additional provider calls. A new key reached the restarted provider once. |

The Docker room-only profile also restored 10 rooms and 10,000 messages on this revision.
Both drills use a single tenant and synthetic data. Scheduled backup RPO was `NOT_RUN`. Multi-writer deployment, production recovery and 24-hour load testing require separate qualification.
