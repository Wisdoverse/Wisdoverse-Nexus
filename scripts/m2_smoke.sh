#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname -- "${BASH_SOURCE[0]}")/.."
cargo build --locked -p nexis-gateway
pnpm --filter @wisdoverse/nexus-sdk build
node --test sdk/typescript/tests/agent_observation.test.cjs
"${NEXIS_SMOKE_PYTHON:-python3}" -m unittest discover -s tests/smoke -p test_agent_observation.py
"${NEXIS_SMOKE_PYTHON:-python3}" tests/smoke/m2_gateway.py
