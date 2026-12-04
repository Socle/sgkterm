#!/bin/sh
# Builds what is published for a version, from its tag: the application and its
# disk image, signed, notarised by Apple and stapled, and the signed update feed,
# all in target/dist/<version>. It sends the application and the image to Apple,
# and publishes nothing.
# Usage: scripts/release.sh <version>
#
# SGKTERM_SIGN_IDENTITY   the Developer ID Application certificate of the keychain
# SGKTERM_UPDATE_KEY      the public key that verifies updates; its private key is
#                         in the keychain, under the account
# SGKTERM_UPDATE_ACCOUNT  (sgkterm when not given)
# SGKTERM_NOTARY_PROFILE  the credentials saved there by notarytool
#                         store-credentials (ssh-app-notary when not given)
set -eu

# Nothing is done: what was asked cannot be released.
refuse() {
    echo "error: $1" >&2
    exit 2
}
# A step failed: nothing of the version is kept.
fail() {
    echo "error: $1" >&2
    exit 1
}

[ $# -eq 1 ] || refuse "usage: $0 <version>"
version=$1
printf '%s\n' "$version" | grep -Eqx '[0-9]+\.[0-9]+\.[0-9]+' ||
    refuse "$version is not a version such as 1.2.3"
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"

identity=${SGKTERM_SIGN_IDENTITY:-}
case $identity in
"Developer ID Application: "*) ;;
*) refuse "a release needs SGKTERM_SIGN_IDENTITY, a Developer ID Application certificate" ;;
esac
key=${SGKTERM_UPDATE_KEY:-}
[ -n "$key" ] || refuse "a release needs SGKTERM_UPDATE_KEY, the public key that verifies updates"
account=${SGKTERM_UPDATE_ACCOUNT:-sgkterm}
profile=${SGKTERM_NOTARY_PROFILE:-ssh-app-notary}
# Installed applications read the published feed, whatever is set here.
unset SGKTERM_UPDATE_FEED

[ -z "$(git status --porcelain)" ] || refuse "the tree has changes that are not in a commit"
tag=v$version
tagged=$(git rev-parse --quiet --verify "refs/tags/$tag^{commit}") || refuse "there is no tag $tag"
[ "$tagged" = "$(git rev-parse HEAD)" ] || refuse "the tag $tag is not what is checked out"
code=$(sed -n '/^\[workspace\.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
[ "$code" = "$version" ] || refuse "the code says version $code, not $version"
output=$root/target/dist/$version
[ ! -e "$output" ] || refuse "$output already exists: remove it to build $version again"

scripts/fetch-sparkle.sh
tools=${SGKTERM_SPARKLE_DIR:-$root/.sparkle}/release/bin
kept=$("$tools/generate_keys" --account "$account" -p) ||
    refuse "the keychain has no update key under the account $account"
[ "$kept" = "$key" ] ||
    refuse "SGKTERM_UPDATE_KEY is not the key of the keychain: installed applications would refuse the update"

# Does nothing unless its script has changed since the last build.
scripts/build-kerberos.sh
scripts/package-macos.sh --publish
app=$root/target/release/SGKterm.app

mkdir -p "$root/target/dist"
work=$(mktemp -d "$root/target/dist/.building.XXXXXX")
trap 'rm -rf "$work"' EXIT

# notarise <file>: has Apple check it, and fails unless it is accepted.
notarise() {
    echo "sending ${1##*/} to Apple"
    answer=$(xcrun notarytool submit "$1" --keychain-profile "$profile" --wait \
        --output-format json) || {
        printf '%s\n' "$answer" >&2
        fail "${1##*/} could not be sent to Apple"
    }
    status=$(printf '%s\n' "$answer" | sed -n 's/.*"status" *: *"\([^"]*\)".*/\1/p')
    if [ "$status" != Accepted ]; then
        submission=$(printf '%s\n' "$answer" | sed -n 's/.*"id" *: *"\([^"]*\)".*/\1/p')
        [ -z "$submission" ] ||
            xcrun notarytool log "$submission" --keychain-profile "$profile" >&2 || true
        fail "Apple did not accept ${1##*/}: ${status:-no status}"
    fi
}

# The application first, so that the copy taken out of the image carries its
# ticket, and opens on a Mac that cannot ask Apple.
ditto -c -k --keepParent "$app" "$work/SGKterm.zip"
notarise "$work/SGKterm.zip"
xcrun stapler staple "$app"

mkdir "$work/image" "$work/feed"
ditto "$app" "$work/image/SGKterm.app"
ln -s /Applications "$work/image/Applications"
image=$work/feed/SGKterm-$version.dmg
hdiutil create -quiet -volname SGKterm -srcfolder "$work/image" -format UDZO "$image"
codesign --force --sign "$identity" --timestamp "$image"
scripts/check-signature.sh "$image"
notarise "$image"
xcrun stapler staple "$image"

# As macOS judges them on another computer.
spctl --assess --type execute "$app"
spctl --assess --type open --context context:primary-signature "$image"

# The feed names the image where it will be published, and signs both.
feed=$work/feed/appcast.xml
"$tools/generate_appcast" --account "$account" \
    --download-url-prefix "https://github.com/Socle/sgkterm/releases/download/$tag/" \
    --maximum-deltas 0 -o "$feed" "$work/feed"
grep -q 'sparkle:edSignature=' "$feed" || fail "the feed does not sign the image"
grep -q 'sparkle-signatures' "$feed" || fail "the feed is not signed"

mv "$work/feed" "$output"
echo "ok: SGKterm $version is ready in $output; nothing is published"
