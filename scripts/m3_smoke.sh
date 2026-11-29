#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname -- "${BASH_SOURCE[0]}")/.."
"${NEXIS_SMOKE_PYTHON:-python3}" tests/smoke/m3_gateway.py
