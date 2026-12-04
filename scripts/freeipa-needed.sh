#!/bin/sh
# Reads the files a change touches, one a line, and prints whether the FreeIPA
# trial has to run for them: its own files, and what signs in to the realm, reads
# its directory and trusts its keys.
# Usage: git diff --name-only --no-renames <base> <head> | scripts/freeipa-needed.sh
set -eu

needed=false
while IFS= read -r file; do
    case $file in
    tests/containers/freeipa/* | \
        crates/sgkterm-core/Cargo.toml | \
        crates/sgkterm-core/src/discovery/* | \
        crates/sgkterm-core/src/kerberos.rs | \
        crates/sgkterm-core/src/ssh/client.rs | \
        crates/sgkterm-core/src/ssh/kerberos.rs | \
        crates/sgkterm-core/tests/freeipa.rs | \
        crates/sgkterm-core/tests/support/* | \
        crates/sgkterm-krb5/* | \
        crates/sgkterm-dns/* | \
        scripts/freeipa-needed.sh | \
        .github/workflows/freeipa.yml) needed=true ;;
    esac
done
echo "$needed"
