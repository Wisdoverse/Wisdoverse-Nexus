#!/usr/bin/env bash
set -euo pipefail

if [[ $# != 2 || -z $1 || -z $2 ]]; then
    echo "Usage: $0 COMPOSE_PROJECT ARCHIVE_PATH" >&2
    exit 2
fi

directory="$(cd -- "$(dirname -- "$2")" && pwd -P)"
archive="$directory/$(basename -- "$2")"
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."

umask 077
exec 9<"$directory"
if ! flock -n 9; then
    echo "A backup already holds the archive directory lock." >&2
    exit 1
fi

temporary="$(mktemp -- "$archive.partial.XXXXXXXX")"
trap 'rm -f -- "$temporary"' EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM

docker compose -f docker-compose.m3.yml --profile m3 -p "$1" \
    exec -T postgres pg_dump --format=custom --no-owner --no-privileges --no-password \
    --username=nexis --dbname=nexis < /dev/null > "$temporary"
if [[ ! -s $temporary ]]; then
    echo "PostgreSQL produced an empty archive." >&2
    exit 1
fi
sync -- "$temporary"
mv -fT -- "$temporary" "$archive"
sync -- "$directory"
