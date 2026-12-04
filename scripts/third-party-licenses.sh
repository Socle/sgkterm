#!/bin/sh
# Prints the licences of the crates a package is built of, from what
# `cargo metadata` says of them. A crate that ships no licence file gets the
# standard text of a licence it offers; one that cannot be given is an error.
# Usage: scripts/third-party-licenses.sh <metadata.json> <package>
set -eu

if [ $# -ne 2 ]; then
    echo "usage: $0 <metadata.json> <package>" >&2
    exit 2
fi
standard=$(CDPATH='' cd -- "$(dirname -- "$0")/licenses" && pwd)
list=$(mktemp)
trap 'rm -f "$list"' EXIT

# What the package depends on to run: neither its tests nor its build scripts.
jq -r --arg package "$2" '
    . as $all
    | ($all.resolve.nodes
        | map({key: .id,
               value: [.deps[] | select(any(.dep_kinds[]; .kind == null)) | .pkg]})
        | from_entries) as $needs
    | ($all.packages[] | select(.name == $package) | .id) as $first
    | ({seen: {}, left: [$first]}
        | until(.left == [];
            .left[0] as $id
            | .left |= .[1:]
            | if .seen[$id] then . else .seen[$id] = true | .left += $needs[$id] end)
        | .seen) as $seen
    # Those of the project are under its own terms; a copy of someone else'\''s
    # crate, though it comes from a folder, is not one of them.
    | ($all.workspace_members | map({key: ., value: true}) | from_entries) as $own
    | [$all.packages[] | select($seen[.id] and ($own[.id] | not))]
    | sort_by(.name, .version)[]
    | [.name, .version, (.license // "-"), (.license_file // "-"),
       ((.authors | map(sub(" *<[^>]*>"; "")) | join(", ")) as $by
        | if $by == "" then "the authors of " + .name else $by end),
       .manifest_path]
    | @tsv' "$1" >"$list"

if [ ! -s "$list" ]; then
    echo "error: no crate found for $2" >&2
    exit 1
fi

rule='================================================================================'
failed=0
tab=$(printf '\t')
while IFS=$tab read -r name version licence file authors manifest; do
    folder=${manifest%/*}
    printf '%s\n%s %s — %s\n%s\n\n' "$rule" "$name" "$version" "$licence" "$rule"
    # The Mozilla licence asks to say where the sources are.
    case $licence in
    *MPL-*) printf 'Source: https://crates.io/crates/%s/%s\n\n' "$name" "$version" ;;
    esac
    granted=0
    for found in "$folder"/[Ll][Ii][Cc][Ee][Nn][SsCc][Ee]* "$folder"/COPYING* \
        "$folder"/UNLICENSE* "$folder"/NOTICE*; do
        [ -f "$found" ] || continue
        cat "$found"
        echo
        case ${found##*/} in
        NOTICE*) ;;
        *) granted=1 ;;
        esac
    done
    if [ "$granted" -eq 0 ] && [ "$file" != - ] && [ -f "$folder/$file" ]; then
        cat "$folder/$file"
        echo
        granted=1
    fi
    if [ "$granted" -eq 0 ]; then
        case $licence in
        *Apache-2.0*)
            cat "$standard/Apache-2.0.txt"
            echo
            ;;
        *MIT*)
            printf 'Copyright (c) %s\n\n' "$authors"
            cat "$standard/MIT.txt"
            echo
            ;;
        *)
            echo "error: no licence text for $name $version ($licence)" >&2
            failed=1
            ;;
        esac
    fi
done <"$list"
exit "$failed"
