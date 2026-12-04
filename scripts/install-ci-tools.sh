#!/bin/sh
# Installs on a CI runner what tools/dev.Dockerfile provides locally, with the
# versions that file declares.
# Usage: scripts/install-ci-tools.sh <install directory>
set -eu

root=${1:?usage: $0 <install directory>}
cd "$(dirname -- "$0")/.."

version() {
    sed -n "s/^ARG $1=//p" tools/dev.Dockerfile
}

# Libraries the user interface is built against.
# shellcheck disable=SC2046
sudo apt-get update --quiet
sudo apt-get install --yes --quiet --no-install-recommends \
    $(grep -v '^#' tools/linux-packages.txt)

rustup toolchain install
rustup component add llvm-tools-preview
# A no-op when the cached directory already holds these versions. Its binaries
# are on the path meanwhile, which cargo otherwise warns about.
PATH="$root/bin:$PATH"
cargo install --locked --root "$root" \
    "cargo-deny@$(version CARGO_DENY_VERSION)" \
    "cargo-llvm-cov@$(version CARGO_LLVM_COV_VERSION)"
