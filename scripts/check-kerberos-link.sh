#!/bin/sh
# Fails when a macOS program is linked to a Kerberos other than the embedded one,
# which the linker would do without a word.
# Usage: scripts/check-kerberos-link.sh <program>...
set -eu

if [ $# -eq 0 ]; then
    echo "usage: $0 <program>..." >&2
    exit 2
fi
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
prefix=${SGKTERM_KRB5_PREFIX:-$root/.kerberos/prefix}

# The frameworks of Apple, and the names of the libraries of any Kerberos.
kerberos='/(Kerberos|GSS|Heimdal)\.framework/|/lib(krb5|krb5support|k5crypto|com_err|gssapi|gssapi_krb5|gssrpc|heimdal[a-z_]*)\.[^/]*dylib'
embedded=0
for program in "$@"; do
    # The first line names the program itself.
    linked=$("${OTOOL:-otool}" -L "$program" | sed '1d' | awk '{print $1}')
    foreign=$(printf '%s\n' "$linked" | grep -E -- "$kerberos" | grep -v -F -- "$prefix/lib/" || true)
    if [ -n "$foreign" ]; then
        echo "error: $program is linked to a Kerberos that is not embedded:" >&2
        printf '%s\n' "$foreign" >&2
        exit 1
    fi
    if printf '%s\n' "$linked" | grep -q -F -- "$prefix/lib/libkrb5."; then
        embedded=1
    fi
done
if [ "$embedded" -eq 0 ]; then
    echo "error: no program is linked to the embedded Kerberos: nothing was checked" >&2
    exit 1
fi
echo "ok: only the embedded Kerberos is linked"
