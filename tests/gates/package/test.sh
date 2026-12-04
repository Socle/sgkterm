#!/bin/sh
# Proves that scripts/package-macos.sh refuses, before building anything, the
# settings that would make an application unable to update safely, or one that
# other Macs would block.
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/../../.." && pwd)
key=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=
feed=https://example.test/appcast.xml
developer="SGKTERM_SIGN_IDENTITY=Developer ID Application: A Maintainer (TEAM000000)"

# refused <description> <text expected> <arguments> [name=value...]
refused() {
    description=$1
    expected=$2
    arguments=$3
    shift 3
    # shellcheck disable=SC2086
    if output=$(env SGKTERM_UPDATE_KEY= SGKTERM_UPDATE_FEED= SGKTERM_VERSION= SGKTERM_SIGN_IDENTITY= "$@" \
        SGKTERM_PACKAGE_CHECK_ONLY=1 "$root/scripts/package-macos.sh" $arguments 2>&1); then
        echo "error: accepted: $description" >&2
        exit 1
    fi
    if ! printf '%s\n' "$output" | grep -q -- "$expected"; then
        echo "error: refused for another reason: $description" >&2
        printf '%s\n' "$output" >&2
        exit 1
    fi
    echo "ok: refused, $description"
}

# accepted <description> <text expected> <arguments> [name=value...]
accepted() {
    description=$1
    expected=$2
    arguments=$3
    shift 3
    # shellcheck disable=SC2086
    if ! output=$(env SGKTERM_UPDATE_KEY= SGKTERM_UPDATE_FEED= SGKTERM_VERSION= SGKTERM_SIGN_IDENTITY= "$@" \
        SGKTERM_PACKAGE_CHECK_ONLY=1 "$root/scripts/package-macos.sh" $arguments 2>&1) ||
        ! printf '%s\n' "$output" | grep -qx -- "$expected"; then
        echo "error: not as expected: $description" >&2
        printf '%s\n' "$output" >&2
        exit 1
    fi
    echo "ok: accepted, $description"
}

accepted "a trial build without engine" "updates: none" ""
accepted "a published build, with the published feed" \
    "updates: https://github.com/Socle/sgkterm/releases/latest/download/appcast.xml" \
    --publish SGKTERM_UPDATE_KEY=$key "$developer"
accepted "a trial of updates from this computer" "updates: http://127.0.0.1:8123/appcast.xml" "" \
    SGKTERM_UPDATE_KEY=$key SGKTERM_UPDATE_FEED=http://127.0.0.1:8123/appcast.xml \
    SGKTERM_VERSION=0.2.0

refused "a published build that could not be updated" "needs SGKTERM_UPDATE_KEY" --publish
refused "a trial build with a key and no feed" "needs SGKTERM_UPDATE_FEED" "" \
    SGKTERM_UPDATE_KEY=$key
refused "a feed without the key that verifies it" "needs SGKTERM_UPDATE_KEY" "" \
    SGKTERM_UPDATE_FEED=$feed
refused "a text that is no key" "not a public key" "" \
    SGKTERM_UPDATE_KEY=secret SGKTERM_UPDATE_FEED=$feed
refused "a feed read in clear" "must be read over https" "" \
    SGKTERM_UPDATE_KEY=$key SGKTERM_UPDATE_FEED=http://example.test/appcast.xml
refused "a published feed on this computer" "must be read over https" --publish \
    "$developer" SGKTERM_UPDATE_KEY=$key SGKTERM_UPDATE_FEED=http://127.0.0.1:8123/appcast.xml
refused "an address that would break Info.plist" "must be read over https" "" \
    SGKTERM_UPDATE_KEY=$key "SGKTERM_UPDATE_FEED=https://example.test/<a>"
refused "another version for a published build" "keeps the version of the code" --publish \
    "$developer" SGKTERM_UPDATE_KEY=$key SGKTERM_VERSION=9.0.0
accepted "an ad hoc signature, without the hardened runtime" "signature: plain" ""
accepted "a self-signed certificate, without it either" "signature: plain" "" \
    "SGKTERM_SIGN_IDENTITY=SGKterm self-signed"
accepted "a trial build signed as a published one" "signature: hardened runtime" "" "$developer"
accepted "a published build, with the hardened runtime" "signature: hardened runtime" \
    --publish SGKTERM_UPDATE_KEY=$key "$developer"
refused "a published build signed ad hoc" "needs SGKTERM_SIGN_IDENTITY" --publish \
    SGKTERM_UPDATE_KEY=$key
refused "a published build with a self-signed certificate" "needs SGKTERM_SIGN_IDENTITY" \
    --publish SGKTERM_UPDATE_KEY=$key "SGKTERM_SIGN_IDENTITY=SGKterm self-signed"
for version in 1.0 1.0.0-beta v1.0.0 1..0; do
    refused "the version $version, which the engine would misorder" "is not a version" "" \
        SGKTERM_VERSION=$version
done
