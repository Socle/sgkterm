#!/bin/sh
# Fails unless an application, or a disk image, is signed as Apple's notary
# service requires: a Developer ID Application certificate of a single team, a
# secure timestamp and, on every program, the hardened runtime, with none of the
# entitlements that would open it to other code.
# Usage: scripts/check-signature.sh <SGKterm.app | SGKterm.dmg>
set -eu

if [ $# -ne 1 ] || [ ! -e "$1" ]; then
    echo "usage: $0 <SGKterm.app | SGKterm.dmg>" >&2
    exit 2
fi
target=$1
codesign=${CODESIGN:-codesign}
failed=0
complain() {
    echo "error: $1" >&2
    failed=1
}

if ! said=$("$codesign" --verify --deep --strict "$target" 2>&1); then
    echo "error: the signature of $target does not verify: $said" >&2
    exit 1
fi

team=
# signed <file> <name shown> [program]
signed() {
    if ! described=$("$codesign" -dvv "$1" 2>&1); then
        complain "$2 is not signed"
        return
    fi
    printf '%s\n' "$described" | grep -q '^Authority=Developer ID Application: ' ||
        complain "$2 is not signed with a Developer ID Application certificate"
    printf '%s\n' "$described" | grep -q '^Timestamp=' ||
        complain "$2 has no secure timestamp"
    its=$(printf '%s\n' "$described" | sed -n 's/^TeamIdentifier=//p')
    case $its in
    '' | 'not set') complain "$2 names no team" ;;
    *)
        team=${team:-$its}
        [ "$its" = "$team" ] || complain "$2 is signed by another team, $its"
        ;;
    esac
    [ $# -lt 3 ] && return
    printf '%s\n' "$described" |
        grep -Eq '^CodeDirectory .*flags=0x[0-9a-f]+\([a-z,-]*runtime[a-z,-]*\)' ||
        complain "$2 does not run with the hardened runtime"
    asked=$("$codesign" -d --entitlements - --xml "$1" 2>/dev/null) || asked=
    for entitlement in $(printf '%s' "$asked" |
        grep -Eo '<key>com\.apple\.security\.(get-task-allow|cs\.[A-Za-z0-9.-]+)</key>' |
        sed 's/<[^>]*>//g'); do
        complain "$2 asks for $entitlement"
    done
}

if [ ! -d "$target" ]; then
    signed "$target" "${target##*/}"
else
    signed "$target" "${target##*/}" program
    # What macOS runs: the program, its libraries and their plugins. A framework
    # also holds files that are no program.
    for folder in MacOS Frameworks PlugIns; do
        [ -d "$target/Contents/$folder" ] || continue
        for file in $(find "$target/Contents/$folder" -type f \
            \( ! -path '*.framework/*' -o -perm -u+x \)); do
            signed "$file" "${file#"$target/Contents/"}" program
        done
    done
fi

if [ "$failed" -ne 0 ]; then
    exit 1
fi
echo "ok: $target is signed as the notary service requires"
