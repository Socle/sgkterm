#!/bin/sh
# Proves that scripts/third-party-licenses.sh gives the licence of everything the
# application is built of, and refuses to leave one out.
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/../../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

fail() {
    echo "error: $1" >&2
    shift
    printf '%s\n' "$@" >&2
    exit 1
}

# crate <name> [file...]: a crate in the folder of its name, with those files.
crate() {
    mkdir -p "$work/$1"
    : >"$work/$1/Cargo.toml"
    name=$1
    shift
    for file in "$@"; do
        echo "text of $file of $name" >"$work/$name/$file"
    done
}
crate app
crate filed LICENSE-MIT NOTICE
crate bare
crate either
crate onlytested LICENSE
crate deeper COPYING
crate own LICENSE
crate vendored LICENSE-MIT
crate copyleft LICENSE

# package <name> <licence> [source]
package() {
    printf '{"id":"%s","name":"%s","version":"1.2.0","license":"%s","license_file":null,"authors":["Jane Doe <jane@example.org>"],"source":%s,"manifest_path":"%s/%s/Cargo.toml"}' \
        "$1" "$1" "$2" "${3:-\"registry\"}" "$work" "$1"
}
# node <name> <dependency:kind>...
node() {
    printf '{"id":"%s","deps":[' "$1"
    shift
    separator=
    for dependency in "$@"; do
        kind=${dependency#*:}
        [ "$kind" = normal ] && kind=null || kind="\"$kind\""
        printf '%s{"pkg":"%s","dep_kinds":[{"kind":%s}]}' "$separator" "${dependency%:*}" "$kind"
        separator=,
    done
    printf ']}'
}
# metadata <extra package or nothing> <extra dependency of app or nothing>
metadata() {
    # The project is made of two crates; a third without a source is a copy of
    # someone else's, kept beside them.
    printf '{"workspace_members":["app","own"],"packages":[%s,%s,%s,%s,%s,%s,%s,%s%s],"resolve":{"nodes":[%s,%s,%s,%s,%s,%s,%s,%s%s]}}\n' \
        "$(package app Proprietary null)" "$(package filed MIT)" "$(package bare MIT)" \
        "$(package either 'MIT OR Apache-2.0')" "$(package onlytested MIT)" \
        "$(package deeper ISC)" "$(package own Proprietary null)" \
        "$(package vendored MIT null)" "${1:+,$1}" \
        "$(node app filed:normal bare:normal either:normal onlytested:dev own:normal vendored:normal ${2:-})" \
        "$(node filed deeper:normal)" "$(node bare)" "$(node either)" "$(node onlytested)" \
        "$(node deeper)" "$(node own)" "$(node vendored)" "${2:+,$(node "${2%:*}")}" \
        >"$work/metadata.json"
}

generate() {
    "$root/scripts/third-party-licenses.sh" "$work/metadata.json" app
}

metadata
output=$(generate) || fail "refused: crates with their licences" "$output"
# expect <description> <text>
expect() {
    printf '%s\n' "$output" | grep -qF -- "$2" || fail "missing: $1" "$output"
    echo "ok: $1"
}
expect "the licence file of a crate" "text of LICENSE-MIT of filed"
expect "its notice" "text of NOTICE of filed"
expect "the crates a crate depends on" "text of COPYING of deeper"
expect "the standard text for a crate without a file" "Permission is hereby granted"
expect "its authors" "Copyright (c) Jane Doe"
expect "Apache preferred when offered" "TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION"
expect "the licence of a copy kept beside the project" "text of LICENSE-MIT of vendored"
if printf '%s\n' "$output" | grep -qE 'jane@example.org|onlytested|of own'; then
    fail "given: an address, a crate only tests use, or one of the project" "$output"
fi
echo "ok: neither addresses, crates of tests nor those of the project"

crate silent
metadata "$(package silent BSD-3-Clause)" silent:normal
if output=$(generate 2>&1); then
    fail "accepted: a licence that cannot be given" "$output"
fi
printf '%s\n' "$output" | grep -q "silent 1.2.0" || fail "refused for another reason" "$output"
echo "ok: refused, a licence that cannot be given"

# The Mozilla licence asks to say where the sources of what is shipped are.
metadata "$(package copyleft MPL-2.0)" copyleft:normal
output=$(generate) || fail "refused: a crate under the MPL" "$output"
expect "where its sources are" "Source: https://crates.io/crates/copyleft/1.2.0"
