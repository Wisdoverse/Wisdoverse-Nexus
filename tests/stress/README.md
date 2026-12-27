# Gateway stress tests

Cargo runs the small [room and message test](../../crates/nexis-gateway/tests/stress.rs) by default.
Each case starts an in-memory gateway on a temporary loopback port.
The client authenticates as the room creator.
It checks each HTTP 201 response, the returned fields and ID uniqueness.

```bash
cargo test --locked -p nexis-gateway --test stress
NEXIS_RATE_LIMIT_RPM=20000 cargo test --locked --release -p nexis-gateway --test stress -- --ignored --test-threads=1 --nocapture
```

The second command runs two workloads in sequence.
The rate limit applies only to the test process.
Each worker waits for the response before the next request.
The Tokio runtime runs concurrent clients and the server on one thread.

| Workload | Workers | Requests per worker | Required throughput |
| --- | ---: | ---: | ---: |
| Create rooms | 500 | 20 | More than 500 rooms/s |
| Send messages in one room | 200 | 50 | More than 1,000 messages/s |

The timer includes the loopback requests and response checks.
It excludes gateway startup, room setup for messages and the final uniqueness check.
The historical tests supplied the thresholds.
A pass gives no production capacity estimate.
See [QP-1](../../docs/en/guides/roadmap-execution.md#qualification-profile-qp-1) for the separate qualification requirements.
