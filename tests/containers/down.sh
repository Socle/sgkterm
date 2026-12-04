#!/bin/sh
# Stops the test realm and removes its volumes and credentials.
set -eu
dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
"$dir/compose.sh" --profile test --profile samba down --volumes --remove-orphans
rm -rf "$dir/.state"
