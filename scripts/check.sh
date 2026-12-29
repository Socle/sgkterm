#!/bin/sh
# Every code check that must pass before a change is merged.
# Run it in the Linux toolchain: scripts/in-docker.sh scripts/check.sh
set -eu

cd "$(dirname -- "$0")/.."

# The same crates are built several times over, and a hosted runner has little
# disk: debug data and incremental files, which no check reads, are left out.
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0

step() {
    printf '\n==> %s\n' "$*"
    "$@"
}

step cargo fmt --all --check
step cargo clippy --workspace --all-targets --locked -- -D warnings
step cargo test --workspace --locked
step cargo llvm-cov --package sgkterm-core --locked --fail-under-lines 80
# The correction carried by the copy of ldap3, and that it is the one built.
step cargo test --locked --package ldap3 --lib
step scripts/check-vendored.sh
step cargo deny --locked check
step scripts/check-core-deps.sh
step scripts/test-lock-changes.sh
step scripts/test-gates.sh
