#!/bin/sh
# Fails when a copy kept in vendor/ is not the one built: an update of the
# dependency takes its place without a word, and what the copy corrects comes
# back. Each folder of vendor/ says in SGKTERM.md what to do then.
# Usage: scripts/check-vendored.sh [<metadata.json> <vendor folder>]
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
case $# in
0)
    metadata=$(mktemp)
    trap 'rm -f "$metadata"' EXIT
    cargo metadata --locked --format-version 1 --manifest-path "$root/Cargo.toml" >"$metadata"
    vendor=$root/vendor
    ;;
2)
    metadata=$1
    vendor=$2
    ;;
*)
    echo "usage: $0 [<metadata.json> <vendor folder>]" >&2
    exit 2
    ;;
esac

failed=0
for folder in "$vendor"/*/; do
    [ -d "$folder" ] || continue
    folder=${folder%/}
    name=${folder##*/}
    built=$(jq -r --arg name "$name" '
        .packages[] | select(.name == $name)
        | "\(.version) \(if .source == null then .manifest_path else .source end)"' "$metadata")
    if [ "$(printf '%s\n' "$built" | cut -d' ' -f2-)" != "$folder/Cargo.toml" ]; then
        echo "error: $name is not only built from vendor/$name:" >&2
        printf '%s\n' "${built:-nothing builds it}" >&2
        echo "See vendor/$name/SGKTERM.md." >&2
        failed=1
    fi
done
if [ "$failed" -ne 0 ]; then
    exit 1
fi
echo "ok: what is kept in vendor/ is what is built"
