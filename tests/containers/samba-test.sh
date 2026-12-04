#!/bin/sh
# Starts a domain served by Samba beside the test servers, checks the discovery
# of an Active Directory against it, and removes everything. KEEP=1 leaves it up.
# Not part of the CI: run it when what reads an Active Directory changes.
set -eu
dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
state=$dir/.state

cleanup() {
    status=$?
    if [ "$status" -ne 0 ]; then
        "$dir/compose.sh" --profile samba logs --tail 40 samba member >&2 || true
    fi
    [ "${KEEP:-0}" = 1 ] || "$dir/down.sh"
    exit "$status"
}
trap cleanup EXIT

command -v cargo >/dev/null 2>&1 || {
    echo "error: cargo is needed, add rustup's directory to PATH" >&2
    exit 1
}
"$dir/up.sh"
# The administrator of the domain, drawn like the other passwords.
grep -q '^AD_ADMIN_PASSWORD=' "$state/env" || (umask 077 &&
    printf 'AD_ADMIN_PASSWORD=Aa1-%s\n' "$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n')" >>"$state/env")
"$dir/compose.sh" --profile samba up --build --detach --wait --quiet-pull samba member

"$dir/compose.sh" --profile samba exec -T member cat /shared/member.known_hosts |
    sed "s/^[^ ]*/[localhost]:${MEMBER_PORT:-18027}/" >"$state/samba.known_hosts"
cat >"$state/samba.krb5.conf" <<CONF
[libdefaults]
    default_realm = AD.SGKTERM.TEST
    dns_lookup_kdc = false
    dns_canonicalize_hostname = false
    rdns = false
    qualify_shortname = ""

[realms]
    AD.SGKTERM.TEST = {
        kdc = 127.0.0.1:${AD_KDC_PORT:-18089}
    }

[domain_realm]
    .ad.sgkterm.test = AD.SGKTERM.TEST
    localhost = AD.SGKTERM.TEST
CONF

configuration=$state/samba.krb5.conf
if [ "$(uname -s)" = Darwin ]; then
    # As in test.sh: the plugins of the embedded Kerberos, outside an application.
    prefix=${SGKTERM_KRB5_PREFIX:-$(CDPATH='' cd -- "$dir/../.." && pwd)/.kerberos/prefix}
    printf '[libdefaults]\n    plugin_base_dir = "%s/lib/krb5/plugins"\n' "$prefix" \
        >"$state/plugins.conf"
    configuration=$state/plugins.conf:$configuration
fi
KRB5_CONFIG="$configuration" CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 \
    cargo test --manifest-path "$dir/../../Cargo.toml" --locked \
    --package sgkterm-core --test samba -- --ignored
