#!/bin/sh
# Starts the test servers, checks them, and removes them. KEEP=1 leaves them up.
set -eu
dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)

cleanup() {
    status=$?
    if [ "$status" -ne 0 ]; then
        "$dir/compose.sh" logs --tail 40 >&2 || true
    fi
    [ "${KEEP:-0}" = 1 ] || "$dir/down.sh"
    exit "$status"
}
trap cleanup EXIT

"$dir/up.sh"
"$dir/compose.sh" --profile test run --rm --no-deps client

# The host reaches the published ports: macOS clients need it.
port=${BASTION_PORT:-18022}
expected=$(cut -d' ' -f2,3 "$dir/.state/known_hosts" | head -1)
ssh-keyscan -T 5 -t ed25519 -p "$port" 127.0.0.1 2>/dev/null | grep -qF -- "$expected"
echo "ok: the host reaches the bastion and recognises its key"
nc -z -w 5 127.0.0.1 "${KDC_PORT:-18088}"
echo "ok: the host reaches the KDC"

# The core opens real sessions: Kerberos, key, agent, password, jump host.
command -v cargo >/dev/null 2>&1 || {
    echo "error: cargo is needed, add rustup's directory to PATH" >&2
    exit 1
}
configuration=$dir/.state/krb5.conf
if [ "$(uname -s)" = Darwin ]; then
    # The embedded Kerberos looks for its plugins where an application installs
    # them: outside one, say where the build left them.
    prefix=${SGKTERM_KRB5_PREFIX:-$(CDPATH='' cd -- "$dir/../.." && pwd)/.kerberos/prefix}
    printf '[libdefaults]\n    plugin_base_dir = "%s/lib/krb5/plugins"\n' "$prefix" \
        >"$dir/.state/plugins.conf"
    configuration=$dir/.state/plugins.conf:$configuration
fi
# As in scripts/check.sh: this build comes on top of those, on the same disk.
KRB5_CONFIG="$configuration" CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 \
    cargo test --manifest-path "$dir/../../Cargo.toml" --locked \
    --package sgkterm-core --test containers -- --ignored
