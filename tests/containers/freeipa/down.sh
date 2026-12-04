#!/bin/sh
# Stops FreeIPA and removes its data and credentials.
set -eu
dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
"$dir/compose.sh" --profile host down --volumes --remove-orphans
rm -rf "$dir/.state"
