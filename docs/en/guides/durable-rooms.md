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
Compose disables the room assistant. Agent runs, WebSocket subscriptions and presence remain process-local.
Search, external indexes, application-layer message encryption and multi-replica delivery are outside this profile.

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

Restrict access to the archive. Wait for a successful dump before using it for restore.
For a running evaluation instance, create a PostgreSQL custom-format archive.

```bash
umask 077
docker compose -p nexis-eval -f docker-compose.m3.yml --profile m3 exec -T postgres \
  pg_dump -U nexis -d nexis -Fc --no-owner --no-privileges > rooms.dump
```

Restore into a **new, empty Compose project**. Choose an unused project name and port.
Start only PostgreSQL before loading the archive. Use the same gateway revision for the first verification.

```bash
export NEXIS_M3_PORT=8081
docker compose -p nexis-restore -f docker-compose.m3.yml --profile m3 up --wait -d postgres
docker compose -p nexis-restore -f docker-compose.m3.yml --profile m3 exec -T postgres \
  pg_restore -U nexis -d nexis --single-transaction --exit-on-error --no-owner --no-privileges < rooms.dump
docker compose -p nexis-restore -f docker-compose.m3.yml --profile m3 up --build --wait -d
```

Verify room access, message IDs, ordering, replies and retry acknowledgements with the client before resuming writes.
Use a matching pre-upgrade backup and gateway revision for rollback.
An older binary can lose compatibility with a newer schema.
An archive represents its snapshot time. It can contain data deleted after that snapshot.
The evaluation profile leaves backup scheduling, expiry, encryption and post-restore deletion reconciliation to the operator.

## Migrate an embedded Rust caller

The HTTP and WebSocket message shapes stay compatible with M1.
Custom Rust `RoomRepository` implementations must distinguish a committed write from a replay using `MessageWrite`.
Implement separate room metadata and history reads.
Apply the optional membership filter before counting or paging rooms.
Propagate repository errors from list, membership and export operations.
Embedded callers can select runtime storage through `router::try_build_runtime_routes().await`.
The synchronous router constructors select memory.

## Reproduce the recovery drill

Use Docker Compose and Python 3.12 from the repository root.

```bash
python3.12 -m venv .venv
.venv/bin/python -m pip install -r tests/smoke/requirements.txt
NEXIS_SMOKE_PYTHON=.venv/bin/python bash scripts/m3_smoke.sh
```

The drill creates isolated projects with ephemeral credentials.
It kills the gateway after HTTP and WebSocket acknowledgements, restarts it, and exercises a separate database outage.
It backs up ten rooms containing 10,000 messages and verifies client histories after restoration into empty storage.
Read `artifacts/m3/report.json` for the tested source, image identities, row counts, fault observations and restore duration.
The workload measures recovery. QP-1 load, the 24-hour soak, scheduled backup intervals and release verification have separate gates.
