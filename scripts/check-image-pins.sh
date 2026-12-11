#!/bin/sh
# Looks that every image the tests build on, pinned by digest, can still be
# pulled. A registry may drop a digest once its tag moved to another build, which
# fails the tests of every pull request at once, whatever they change.
# Usage: scripts/check-image-pins.sh
set -eu

cd "$(dirname -- "$0")/.."

refs=$(
    {
        grep -rhE '^[[:space:]]*image:[[:space:]]*[^[:space:]]+@sha256:' tests tools --include='*.yaml' --include='*.yml' |
            sed -E 's/^[[:space:]]*image:[[:space:]]*//'
        grep -rhE '^FROM[[:space:]]+[^[:space:]]+@sha256:' tests tools --include='*Dockerfile' |
            sed -E 's/^FROM[[:space:]]+//; s/[[:space:]].*$//'
    } | sort -u
)
[ -n "$refs" ] || {
    echo "error: no image pinned by digest was found" >&2
    exit 1
}

failed=0
for ref in $refs; do
    if docker manifest inspect "$ref" >/dev/null 2>&1; then
        echo "ok: $ref"
    else
        echo "error: cannot be pulled any more: $ref" >&2
        failed=1
    fi
done
exit "$failed"
