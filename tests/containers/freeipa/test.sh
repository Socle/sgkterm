#!/bin/sh
# Installs FreeIPA, checks it, and removes it. KEEP=1 leaves it up.
set -eu
dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)

cleanup() {
    status=$?
    if [ "$status" -ne 0 ]; then
        "$dir/compose.sh" logs --tail 60 >&2 || true
    fi
    [ "${KEEP:-0}" = 1 ] || "$dir/down.sh"
    exit "$status"
}
trap cleanup EXIT

"$dir/up.sh"
"$dir/compose.sh" exec -T ipa /scripts/check.sh

nc -z -w 5 127.0.0.1 "${IPA_KDC_PORT:-18188}"
nc -z -w 5 127.0.0.1 "${IPA_LDAP_PORT:-18389}"
echo "ok: the host reaches the KDC and the directory"

# The tests reach web1 by its name, which Kerberos knows it by.
grep -q 'web1\.ipa\.sgkterm\.test' /etc/hosts || {
    echo "error: add '127.0.0.1 web1.ipa.sgkterm.test' to /etc/hosts" >&2
    exit 1
}

# The core signs in, discovers the servers and opens one.
command -v cargo >/dev/null 2>&1 || {
    echo "error: cargo is needed, add rustup's directory to PATH" >&2
    exit 1
}
KRB5_CONFIG="$dir/.state/krb5.conf" CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 \
    cargo test --manifest-path "$dir/../../../Cargo.toml" --locked \
    --package sgkterm-core --test freeipa -- --ignored
