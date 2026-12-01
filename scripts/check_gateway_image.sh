#!/usr/bin/env bash
set -euo pipefail

image=${1:?Pass the locally loaded gateway image}
container=$(docker run --pull=never --detach --network none \
  -e NEXIS_ENV=development -e NEXIS_AGENT_ENABLED=false -e NEXIS_DEFAULT_PROVIDER=mock "$image")
trap 'docker rm -f "$container" >/dev/null' EXIT

for _ in {1..30}; do
  if [[ "$(docker exec "$container" curl --fail --silent --max-time 1 \
    --output /dev/null --write-out '%{http_code}' http://127.0.0.1:8080/ready || true)" == 200 ]]; then
    printf '%s\n' "Gateway image answered /ready with HTTP 200"
    exit 0
  fi
  sleep 1
done

printf '%s\n' "Gateway image did not become ready" >&2
exit 1
