#!/bin/sh
# Fetches Sparkle, the update engine of the macOS application, into
# .sparkle/release. Does nothing when what is there was fetched by this very
# script.
# Usage: scripts/fetch-sparkle.sh
#
# The archive is that of the release, checked against the fingerprint below.
# Renovate changes both lines together; by hand, compare the archive with the
# fingerprint GitHub announces for it before writing it here.
set -eu

# renovate: datasource=github-release-attachments depName=sparkle-project/Sparkle extractVersion=^(?<version>\d+\.\d+\.\d+)$
SPARKLE_VERSION=2.11.0
SPARKLE_SHA256=34940e60a4f8a0b1c3bcbb8a6ecc15a0708b55d0b667e9a3bfc732df354bb89e

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
work=${SGKTERM_SPARKLE_DIR:-$root/.sparkle}
release=$work/release
stamp=$release/.fetched
wanted=$(shasum -a 256 "$0" | cut -d' ' -f1)
if [ -f "$stamp" ] && [ "$(cat "$stamp")" = "$wanted" ]; then
    echo "Sparkle $SPARKLE_VERSION is already in $release"
    exit 0
fi

archive=$work/dl/Sparkle-$SPARKLE_VERSION.tar.xz
mkdir -p "$work/dl"
if [ ! -f "$archive" ]; then
    curl --fail --silent --show-error --location --proto '=https' --tlsv1.2 \
        --output "$archive.part" \
        "https://github.com/sparkle-project/Sparkle/releases/download/$SPARKLE_VERSION/Sparkle-$SPARKLE_VERSION.tar.xz"
    mv "$archive.part" "$archive"
fi
if ! echo "$SPARKLE_SHA256  $archive" | shasum -a 256 -c - >/dev/null 2>&1; then
    echo "error: ${archive##*/} is not the expected archive; delete $archive" >&2
    exit 1
fi

# Unpacked apart, so that nothing is left of another version.
rm -rf "$release" "$work/unpacking"
mkdir "$work/unpacking"
tar -xJf "$archive" -C "$work/unpacking"
for part in Sparkle.framework LICENSE bin/sign_update bin/generate_appcast; do
    if [ ! -e "$work/unpacking/$part" ]; then
        echo "error: ${archive##*/} holds no $part" >&2
        exit 1
    fi
done
printf '%s\n' "$wanted" >"$work/unpacking/.fetched"
mv "$work/unpacking" "$release"
echo "ok: Sparkle $SPARKLE_VERSION is in $release"
