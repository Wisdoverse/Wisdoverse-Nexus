#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname -- "${BASH_SOURCE[0]}")/.."
export PYTHONPATH="$PWD/sdk/python${PYTHONPATH:+:$PYTHONPATH}"
"${NEXIS_SMOKE_PYTHON:-python3}" tests/smoke/m3_agent_gateway.py
