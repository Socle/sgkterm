#!/bin/sh
# Proves that scripts/check-vendored.sh notices a copy of a dependency that is no
# longer the one built.
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/../../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/vendor/ldap3"

fail() {
    echo "error: $1" >&2
    shift
    printf '%s\n' "$@" >&2
    exit 1
}

copy="{\"name\":\"ldap3\",\"version\":\"0.12.1\",\"source\":null,\"manifest_path\":\"$work/vendor/ldap3/Cargo.toml\"}"
published='{"name":"ldap3","version":"0.12.2","source":"registry+index","manifest_path":"/cargo/ldap3/Cargo.toml"}'
other='{"name":"ldap","version":"1.0.0","source":"registry+index","manifest_path":"/cargo/ldap/Cargo.toml"}'

# check <package...>: runs the gate on a build made of those packages.
check() {
    list=
    for package in "$@"; do
        list=$list${list:+,}$package
    done
    printf '{"packages":[%s]}\n' "$list" >"$work/metadata.json"
    "$root/scripts/check-vendored.sh" "$work/metadata.json" "$work/vendor" 2>&1
}

output=$(check "$copy" "$other") || fail "refused: the copy is built" "$output"
echo "ok: accepted, the copy is built"

# refused <description> <package...>
refused() {
    description=$1
    shift
    if output=$(check "$@"); then
        fail "accepted: $description" "$output"
    fi
    printf '%s\n' "$output" | grep -q "ldap3" ||
        fail "refused for another reason: $description" "$output"
    echo "ok: refused, $description"
}

refused "the published crate in its place" "$published" "$other"
refused "the published crate beside it" "$copy" "$published"
refused "a copy nothing builds" "$other"
