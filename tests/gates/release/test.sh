#!/bin/sh
# Proves that scripts/release.sh only builds a version from its tag, and keeps
# nothing of one that Apple, macOS or the update engine would not accept.
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/../../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export FAKE_LOG="$work/log"
# Neither the settings of whoever runs this, nor their hooks and signatures.
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_NAME=Test GIT_AUTHOR_EMAIL=test@example.test
export GIT_COMMITTER_NAME=Test GIT_COMMITTER_EMAIL=test@example.test

mkdir -p "$work/bin"
for tool in xcrun ditto hdiutil codesign spctl; do
    ln -s "$root/tests/gates/release/bin/apple" "$work/bin/$tool"
done
PATH="$work/bin:$PATH"

repository=$work/repository
output=$repository/target/dist/0.1.0

# stub <path>: writes a script of the repository from the standard input.
stub() {
    mkdir -p "$(dirname -- "$repository/$1")"
    {
        echo '#!/bin/sh'
        echo 'set -eu'
        cat
    } >"$repository/$1"
    chmod +x "$repository/$1"
}

# Makes a repository ready to release 0.1.0 anew; each case then spoils one thing.
ready() {
    rm -rf "$repository"
    : >"$FAKE_LOG"
    mkdir -p "$repository/scripts"
    cp "$root/scripts/release.sh" "$repository/scripts/"
    printf '[workspace]\n\n[workspace.package]\nversion = "0.1.0"\n\n[profile.release]\n' \
        >"$repository/Cargo.toml"
    printf 'target/\n.sparkle/\n' >"$repository/.gitignore"
    stub scripts/build-kerberos.sh <<'SH'
echo build-kerberos >>"$FAKE_LOG"
SH
    stub scripts/fetch-sparkle.sh <<'SH'
echo fetch-sparkle >>"$FAKE_LOG"
SH
    stub scripts/package-macos.sh <<'SH'
echo "package $* feed=${SGKTERM_UPDATE_FEED:-published}" >>"$FAKE_LOG"
mkdir -p "$(dirname -- "$0")/../target/release/SGKterm.app/Contents"
SH
    stub scripts/check-signature.sh <<'SH'
echo "check-signature ${1##*/}" >>"$FAKE_LOG"
[ -z "${FAKE_BAD_SIGNATURE:-}" ] || { echo "error: it does not verify" >&2; exit 1; }
SH
    stub .sparkle/release/bin/generate_keys <<'SH'
echo "generate_keys $*" >>"$FAKE_LOG"
echo "${FAKE_KEPT_KEY:-the-public-key}"
SH
    stub .sparkle/release/bin/generate_appcast <<'SH'
line=generate_appcast
for argument; do
    line="$line $argument"
    [ "${previous:-}" != -o ] || feed=$argument
    previous=$argument
done
echo "$line" | sed "s| /[^ ]*/| |g" >>"$FAKE_LOG"
echo '<enclosure sparkle:edSignature="c2lnbmVk"/>' >"$feed"
[ -n "${FAKE_UNSIGNED_FEED:-}" ] || printf '<!-- sparkle-signatures:\n-->\n' >>"$feed"
SH
    git -C "$repository" init --quiet
    git -C "$repository" add --all
    git -C "$repository" commit --quiet --message "chore: release 0.1.0"
    git -C "$repository" tag v0.1.0
}

fail() {
    echo "error: $1" >&2
    shift
    printf '%s\n' "$@" >&2
    exit 1
}

# release <version> [name=value...]
release() {
    version=$1
    shift
    env SGKTERM_SIGN_IDENTITY="Developer ID Application: A Maintainer (TEAM000000)" \
        SGKTERM_UPDATE_KEY=the-public-key SGKTERM_UPDATE_ACCOUNT= SGKTERM_NOTARY_PROFILE= \
        SGKTERM_UPDATE_FEED= SGKTERM_SPARKLE_DIR= "$@" \
        "$repository/scripts/release.sh" "$version" 2>&1
}

# refused <description> <text expected> <version> [name=value...]
# Nothing is fetched, built or sent.
refused() {
    description=$1
    expected=$2
    shift 2
    : >"$FAKE_LOG"
    if said=$(release "$@"); then
        fail "released: $description" "$said"
    fi
    printf '%s\n' "$said" | grep -q -- "$expected" ||
        fail "refused for another reason: $description" "$said"
    if grep -Eq '^(package|xcrun|build-kerberos)' "$FAKE_LOG"; then
        fail "built or sent something: $description" "$(cat "$FAKE_LOG")"
    fi
    echo "ok: refused, $description"
}

# stopped <description> <text expected> <call that must not follow> [name=value...]
# Nothing is kept.
stopped() {
    description=$1
    expected=$2
    never=$3
    shift 3
    if said=$(release 0.1.0 "$@"); then
        fail "released: $description" "$said"
    fi
    printf '%s\n' "$said" | grep -q -- "$expected" ||
        fail "stopped for another reason: $description" "$said"
    if grep -q -- "$never" "$FAKE_LOG"; then
        fail "went on after: $description" "$(cat "$FAKE_LOG")"
    fi
    [ ! -e "$output" ] || fail "kept a version: $description"
    echo "ok: stopped, $description"
}

ready
said=$(release 0.1.0) || fail "refused: a version ready to be released" "$said"
expected='generate_keys --account sgkterm -p
package --publish feed=published
ditto -c -k --keepParent SGKterm.app SGKterm.zip
xcrun notarytool submit SGKterm.zip --keychain-profile ssh-app-notary --wait --output-format json
xcrun stapler staple SGKterm.app
ditto SGKterm.app SGKterm.app
hdiutil create -quiet -volname SGKterm -srcfolder image -format UDZO SGKterm-0.1.0.dmg
codesign --force --sign Developer ID Application: A Maintainer (TEAM000000) --timestamp SGKterm-0.1.0.dmg
check-signature SGKterm-0.1.0.dmg
xcrun notarytool submit SGKterm-0.1.0.dmg --keychain-profile ssh-app-notary --wait --output-format json
xcrun stapler staple SGKterm-0.1.0.dmg
spctl --assess --type execute SGKterm.app
spctl --assess --type open --context context:primary-signature SGKterm-0.1.0.dmg
generate_appcast --account sgkterm --download-url-prefix https://github.com/Socle/sgkterm/releases/download/v0.1.0/ --maximum-deltas 0 -o appcast.xml feed'
performed=$(grep -Ev '^(fetch-sparkle|build-kerberos)$' "$FAKE_LOG")
[ "$performed" = "$expected" ] || fail "other steps than expected" "$performed"
[ -f "$output/SGKterm-0.1.0.dmg" ] && [ -f "$output/appcast.xml" ] ||
    fail "the image and the feed are not where they were announced" "$said"
[ "$(ls -A "$repository/target/dist")" = 0.1.0 ] || fail "left what it built with"
printf '%s\n' "$said" | grep -q "nothing is published" || fail "does not say what is left" "$said"
echo "ok: releases a version from its tag, each step in order"

refused "a version already built" "already exists" 0.1.0

ready
said=$(release 0.1.0 SGKTERM_NOTARY_PROFILE=other SGKTERM_UPDATE_ACCOUNT=another \
    SGKTERM_UPDATE_FEED=https://example.test/appcast.xml) || fail "refused: other names" "$said"
grep -q -- '--keychain-profile other ' "$FAKE_LOG" && grep -q -- '--account another ' "$FAKE_LOG" &&
    grep -q 'feed=published' "$FAKE_LOG" ||
    fail "the names given are not those used" "$(cat "$FAKE_LOG")"
echo "ok: takes the names it is given, and only the published feed"

ready
refused "a version that is no version" "is not a version" v0.1.0

ready
refused "no certificate" "needs SGKTERM_SIGN_IDENTITY" 0.1.0 SGKTERM_SIGN_IDENTITY=
refused "a self-signed certificate" "needs SGKTERM_SIGN_IDENTITY" 0.1.0 \
    "SGKTERM_SIGN_IDENTITY=SGKterm self-signed"
refused "no update key" "needs SGKTERM_UPDATE_KEY" 0.1.0 SGKTERM_UPDATE_KEY=
refused "a key that is not that of the keychain" "not the key of the keychain" 0.1.0 \
    FAKE_KEPT_KEY=another-key

ready
echo '# a change' >>"$repository/Cargo.toml"
refused "a modified tree" "not in a commit" 0.1.0

ready
: >"$repository/stray"
refused "a file that is in no commit" "not in a commit" 0.1.0

ready
refused "a version without tag" "there is no tag v0.2.0" 0.2.0

ready
git -C "$repository" commit --quiet --allow-empty --message "feat: later"
refused "a tag left behind" "is not what is checked out" 0.1.0

ready
git -C "$repository" tag v0.2.0
refused "code of another version" "the code says version 0.1.0" 0.2.0

ready
stopped "an application Apple rejects" "did not accept SGKterm.zip" "stapler" \
    FAKE_REJECTS=SGKterm.zip
grep -q 'notarytool log 0000-SGKterm.zip' "$FAKE_LOG" || fail "the log of the rejection is not asked"

ready
stopped "an image Apple rejects" "did not accept SGKterm-0.1.0.dmg" "generate_appcast" \
    FAKE_REJECTS=SGKterm-0.1.0.dmg

ready
stopped "a signature that does not verify" "does not verify" "dmg --keychain-profile" \
    FAKE_BAD_SIGNATURE=yes

ready
stopped "an application macOS would block" "rejected" "generate_appcast" FAKE_BLOCKED=yes

ready
stopped "a feed that is not signed" "the feed is not signed" "nothing-follows" \
    FAKE_UNSIGNED_FEED=yes
