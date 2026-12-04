#!/bin/sh
# Proves that scripts/check-signature.sh only accepts what Apple's notary service
# would, and nothing that opens the application to other code.
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/../../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export CODESIGN="$root/tests/gates/signature/codesign"
export FAKE_SIGNATURES="$work/signatures"

app=$work/SGKterm.app
contents=$app/Contents
engine=$contents/Frameworks/Sparkle.framework/Versions/B
image=$work/SGKterm.dmg

# describe <name> [flags]: signs what is named, as codesign tells it.
describe() {
    cat >"$FAKE_SIGNATURES/$1" <<SIGNATURE
Identifier=$1
CodeDirectory v=20500 size=1 flags=${2:-0x10000(runtime)} hashes=1+0 location=embedded
Authority=Developer ID Application: A Maintainer (TEAM000000)
Authority=Developer ID Certification Authority
Authority=Apple Root CA
Timestamp=28 Nov 2026 at 10:00:00
TeamIdentifier=TEAM000000
SIGNATURE
}

# Makes a soundly signed application and image anew; each case then spoils one.
sound() {
    rm -rf "$app" "$FAKE_SIGNATURES"
    mkdir -p "$contents/MacOS" "$contents/Frameworks" "$contents/PlugIns/krb5/tls" \
        "$engine/Resources" "$FAKE_SIGNATURES"
    for file in "$contents/MacOS/sgkterm" "$contents/Frameworks/libkrb5.dylib" \
        "$contents/PlugIns/krb5/tls/k5tls.so" "$engine/Autoupdate"; do
        : >"$file"
        describe "${file##*/}"
    done
    chmod +x "$engine/Autoupdate"
    # A file of a framework that is no program, and so carries no signature.
    echo words >"$engine/Resources/Info.plist"
    : >"$image"
    describe SGKterm.app
    describe SGKterm.dmg '0x0(none)'
}

fail() {
    echo "error: $1" >&2
    shift
    printf '%s\n' "$@" >&2
    exit 1
}

# accepted <description> [target]
accepted() {
    output=$("$root/scripts/check-signature.sh" "${2:-$app}" 2>&1) ||
        fail "refused: $1" "$output"
    echo "ok: accepted, $1"
}

# refused <description> <text expected in the output> [target]
refused() {
    if output=$("$root/scripts/check-signature.sh" "${3:-$app}" 2>&1); then
        fail "accepted: $1" "$output"
    fi
    printf '%s\n' "$output" | grep -q -- "$2" ||
        fail "refused for another reason: $1" "$output"
    echo "ok: refused, $1"
}

# changed <name> <expression>: rewrites a signature through sed.
changed() {
    sed "$2" "$FAKE_SIGNATURES/$1" >"$work/signature"
    cp "$work/signature" "$FAKE_SIGNATURES/$1"
}

# asks <name> <entitlement>: as codesign prints them, on a single line.
asks() {
    printf '<?xml version="1.0"?><plist><dict><key>%s</key><true/></dict></plist>' "$2" \
        >"$FAKE_SIGNATURES/$1.entitlements"
}

sound
accepted "a signed application"
accepted "a signed disk image" "$image"

sound
: >"$FAKE_SIGNATURES/broken"
refused "a signature that does not verify" "does not verify"

sound
rm "$FAKE_SIGNATURES/k5tls.so"
refused "a plugin with no signature" "k5tls.so is not signed"

sound
changed libkrb5.dylib '/^Authority=Developer ID Application/d'
refused "a library signed with another certificate" \
    "libkrb5.dylib is not signed with a Developer ID"

sound
changed sgkterm 's/Developer ID Application: A Maintainer/SGKterm self-signed/'
refused "a self-signed program" "sgkterm is not signed with a Developer ID"

sound
changed Autoupdate '/^Timestamp=/d'
refused "a signature without timestamp" "Autoupdate has no secure timestamp"

sound
changed sgkterm 's/0x10000(runtime)/0x0(none)/'
refused "a program without the hardened runtime" "sgkterm does not run with the hardened runtime"

sound
changed Autoupdate 's/0x10000(runtime)/0x2(adhoc)/'
refused "an engine helper without it" "Autoupdate does not run with the hardened runtime"

sound
changed Autoupdate 's/0x10000(runtime)/0x10002(adhoc,runtime)/'
accepted "other flags beside the hardened runtime"

sound
changed k5tls.so 's/^TeamIdentifier=.*/TeamIdentifier=OTHER00000/'
refused "a plugin of another team" "k5tls.so is signed by another team"

sound
changed SGKterm.app 's/^TeamIdentifier=.*/TeamIdentifier=not set/'
refused "an application of no team" "SGKterm.app names no team"

for entitlement in com.apple.security.get-task-allow \
    com.apple.security.cs.disable-library-validation \
    com.apple.security.cs.allow-dyld-environment-variables; do
    sound
    asks sgkterm "$entitlement"
    refused "the entitlement $entitlement" "sgkterm asks for $entitlement"
done

sound
asks SGKterm.app com.apple.security.cs.disable-library-validation
refused "an entitlement on the whole application" "SGKterm.app asks for"

# What Sparkle carries as it is published.
sound
asks Autoupdate com.apple.application-identifier
accepted "an entitlement that opens nothing"

sound
changed SGKterm.dmg '/^Timestamp=/d'
refused "a disk image without timestamp" "SGKterm.dmg has no secure timestamp" "$image"

sound
rm "$FAKE_SIGNATURES/SGKterm.dmg"
refused "an unsigned disk image" "SGKterm.dmg is not signed" "$image"

if "$root/scripts/check-signature.sh" "$work/absent.app" >/dev/null 2>&1; then
    fail "accepted: an application that is not there"
fi
echo "ok: refused, an application that is not there"
