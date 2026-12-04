#!/bin/sh
# Proves that scripts/freeipa-needed.sh asks for the FreeIPA trial when what
# signs in to the realm changes, and only then.
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/../../.." && pwd)

# expect <answer> <changed file...>
expect() {
    wanted=$1
    shift
    got=$(printf '%s\n' "$@" | "$root/scripts/freeipa-needed.sh")
    if [ "$got" != "$wanted" ]; then
        echo "error: $*: expected $wanted, got $got" >&2
        exit 1
    fi
    echo "ok: $wanted for $*"
}

expect true tests/containers/freeipa/scripts/seed.sh
expect true crates/sgkterm-core/Cargo.toml
expect true crates/sgkterm-core/src/discovery/evaluate.rs
expect true crates/sgkterm-core/src/kerberos.rs
expect true crates/sgkterm-core/src/ssh/client.rs
expect true crates/sgkterm-core/src/ssh/kerberos.rs
expect true crates/sgkterm-core/tests/freeipa.rs
expect true crates/sgkterm-core/tests/support/mod.rs
expect true crates/sgkterm-krb5/src/lib.rs
expect true crates/sgkterm-dns/src/lib.rs
expect true .github/workflows/freeipa.yml
expect true scripts/freeipa-needed.sh
expect true README.md crates/sgkterm-dns/Cargo.toml
expect false README.md crates/sgkterm-app/src/main.rs
expect false crates/sgkterm-core/src/ssh/client.rs.orig
expect false docs/crates/sgkterm-dns/note.md
expect false ""
