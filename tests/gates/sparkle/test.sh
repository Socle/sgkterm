#!/bin/sh
# Proves that scripts/fetch-sparkle.sh only unpacks the archive it expects.
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/../../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

version=$(sed -n 's/^SPARKLE_VERSION=//p' "$root/scripts/fetch-sparkle.sh")
mkdir "$work/dl"
# Found there, it is not downloaded again.
echo "another archive" >"$work/dl/Sparkle-$version.tar.xz"
if output=$(SGKTERM_SPARKLE_DIR="$work" "$root/scripts/fetch-sparkle.sh" 2>&1); then
    echo "error: accepted: another archive" >&2
    exit 1
fi
if ! printf '%s\n' "$output" | grep -q "is not the expected archive" ||
    [ -e "$work/release" ] || [ -e "$work/unpacking" ]; then
    echo "error: another archive was not refused as it should" >&2
    printf '%s\n' "$output" >&2
    exit 1
fi
echo "ok: refused, an archive other than the expected one"
