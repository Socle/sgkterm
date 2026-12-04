#!/bin/sh
# docker compose for the FreeIPA realm, with the credentials of the current run.
set -eu
dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
env=$dir/.state/env
[ -f "$env" ] || env=/dev/null
exec docker compose --env-file "$env" --file "$dir/compose.yaml" "$@"
