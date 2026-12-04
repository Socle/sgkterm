#!/bin/sh
# Runs a command in the Linux toolchain container, from the repository root.
# Usage: scripts/in-docker.sh scripts/check.sh
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
image=sgkterm-dev

docker build --quiet --tag "$image" --file "$root/tools/dev.Dockerfile" "$root/tools" >/dev/null

exec docker run --rm \
    --volume "$root:/work" \
    --env CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}" \
    --env LIBGSSAPI_PREFIX= \
    --volume sgkterm-cargo-registry:/usr/local/cargo/registry \
    --volume sgkterm-cargo-git:/usr/local/cargo/git \
    --volume sgkterm-cargo-advisories:/usr/local/cargo/advisory-dbs \
    --volume sgkterm-target:/target \
    "$image" "$@"
