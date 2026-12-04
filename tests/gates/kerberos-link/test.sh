#!/bin/sh
# Proves that scripts/check-kerberos-link.sh only accepts the embedded Kerberos.
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/../../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export OTOOL="$root/tests/gates/kerberos-link/otool"
export SGKTERM_KRB5_PREFIX=/opt/embedded

# check <library...>: runs the gate on a program linked to those libraries.
check() {
    printf '%s\n' /usr/lib/libSystem.B.dylib "$@" >"$work/program"
    "$root/scripts/check-kerberos-link.sh" "$work/program" 2>&1
}

fail() {
    echo "error: $1" >&2
    shift
    printf '%s\n' "$@" >&2
    exit 1
}

# refused <description> <text expected in the output> <library...>
refused() {
    description=$1
    expected=$2
    shift 2
    if output=$(check "$@"); then
        fail "accepted: $description" "$output"
    fi
    printf '%s\n' "$output" | grep -q -- "$expected" ||
        fail "refused for another reason: $description" "$output"
    echo "ok: refused, $description"
}

embedded=/opt/embedded/lib/libkrb5.3.3.dylib
output=$(check "$embedded" /opt/embedded/lib/libgssapi_krb5.2.2.dylib) ||
    fail "refused: the embedded Kerberos" "$output"
echo "ok: accepted, the embedded Kerberos"
for library in \
    /System/Library/Frameworks/Kerberos.framework/Versions/A/Kerberos \
    /System/Library/Frameworks/GSS.framework/Versions/A/GSS \
    /usr/lib/libkrb5.dylib \
    /usr/lib/libgssapi_krb5.dylib \
    /opt/homebrew/opt/krb5/lib/libk5crypto.3.1.dylib; do
    refused "$library beside the embedded one" "$library" "$embedded" "$library"
done
refused "a program without Kerberos" "nothing was checked"
