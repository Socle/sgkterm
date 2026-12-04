#!/bin/sh
# Proves that each home-made gate rejects what it is meant to reject.
set -eu

cd "$(dirname -- "$0")/.."
root=$(pwd)

# expect_failure <description> <text expected in the output> <command...>
expect_failure() {
    description=$1
    expected=$2
    shift 2
    if output=$("$@" 2>&1); then
        echo "error: not rejected: $description" >&2
        exit 1
    fi
    if ! printf '%s\n' "$output" | grep -q -- "$expected"; then
        echo "error: failed for another reason: $description" >&2
        printf '%s\n' "$output" >&2
        exit 1
    fi
    echo "ok: $description"
}

expect_failure "a GPL dependency" "GPL-3.0" \
    cargo deny --locked --manifest-path tests/gates/gpl-dependency/app/Cargo.toml \
    --config "$root/deny.toml" check licenses

expect_failure "a user interface library in the core" "depends on user interface libraries" \
    scripts/check-core-deps.sh tests/gates/ui-in-core/core/Cargo.toml core-with-ui

tests/gates/merge/test.sh

tests/gates/kerberos-link/test.sh

tests/gates/licences/test.sh

tests/gates/bundle/test.sh

tests/gates/sparkle/test.sh

tests/gates/package/test.sh

tests/gates/signature/test.sh

tests/gates/release/test.sh

tests/gates/vendored/test.sh

tests/gates/freeipa-needed/test.sh

tests/gates/linux-releases/test.sh
