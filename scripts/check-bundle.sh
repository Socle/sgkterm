#!/bin/sh
# Fails when an assembled macOS application is not fit to be handed to others:
# it names a folder of the computer that built it, one of its files asks for a
# newer macOS than it announces, it does not say why it reaches the local
# network, it is not named as its identifier tells, its icon or a licence of what
# it carries is missing, or its update engine is not set to be safe. A published application must have one.
# Usage: scripts/check-bundle.sh [--any-paths] <SGKterm.app>
#
# --any-paths leaves the folders unchecked, for a debug build. SGKTERM_BUILD_PATHS
# lists the folders to look for, separated by colons; by default the home of the
# user and this checkout.
set -eu

paths=yes
if [ "${1:-}" = --any-paths ]; then
    paths=no
    shift
fi
if [ $# -ne 1 ] || [ ! -d "$1/Contents" ]; then
    echo "usage: $0 [--any-paths] <SGKterm.app>" >&2
    exit 2
fi
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
app=$1
contents=$app/Contents
failed=0
complain() {
    echo "error: $1" >&2
    failed=1
}

# What macOS runs: the program, its libraries and their plugins. A framework
# also holds files that are no program.
code() {
    for folder in MacOS Frameworks PlugIns; do
        [ ! -d "$contents/$folder" ] ||
            find "$contents/$folder" -type f \( ! -path '*.framework/*' -o -perm -u+x \)
    done
}

# value <key>: the text or number Info.plist gives it, or true or false.
value() {
    sed -n "s|.*<key>$1</key><string>\([^<]*\)</string>.*|\1|p
        s|.*<key>$1</key><integer>\([0-9]*\)</integer>.*|\1|p
        s|.*<key>$1</key><\(true\)/>.*|\1|p
        s|.*<key>$1</key><\(false\)/>.*|\1|p" "$contents/Info.plist"
}

announced=$(value LSMinimumSystemVersion)
[ -n "$announced" ] || complain "Info.plist announces no minimum macOS"
for file in $(code); do
    required=$("${OTOOL:-otool}" -l "$file" | awk '
        /LC_BUILD_VERSION/ { wanted = "minos" }
        /LC_VERSION_MIN_MACOSX/ { wanted = "version" }
        wanted != "" && $1 == wanted { print $2; exit }')
    if [ -z "$required" ]; then
        complain "${file#"$contents/"} names no minimum macOS"
    elif ! echo "$required ${announced:-0}" | awk '{
            split($1, asked, "."); split($2, said, ".")
            exit !(asked[1] + 0 < said[1] + 0 ||
                   (asked[1] + 0 == said[1] + 0 && asked[2] + 0 <= said[2] + 0))
        }'; then
        complain "${file#"$contents/"} requires macOS $required, more than the $announced announced"
    fi
done

if [ "$paths" = yes ]; then
    list=${SGKTERM_BUILD_PATHS:-$HOME:$root}
    old=$IFS
    IFS=:
    for folder in $list; do
        IFS=$old
        # Every file counts: a path in a resource tells as much as in a program.
        for file in $(grep -rlaF -- "$folder" "$app" || true); do
            complain "${file#"$contents/"} names $folder"
        done
    done
    IFS=$old
fi

# What macOS calls it, in its menu bar and elsewhere, goes with its identifier.
identifier=$(value CFBundleIdentifier)
case $identifier in
com.sgkterm.desktop) expected=SGKterm ;;
com.sgkterm.desktop.dev) expected="SGKterm Dev" ;;
*)
    expected=
    complain "the identifier $identifier is not one of SGKterm"
    ;;
esac
[ -z "$expected" ] || [ "$(value CFBundleName)" = "$expected" ] ||
    complain "the application is not named $expected"

icon=$(value CFBundleIconFile)
if [ -z "$icon" ]; then
    complain "Info.plist announces no icon"
elif [ ! -s "$contents/Resources/${icon%.icns}.icns" ]; then
    complain "the icon ${icon%.icns}.icns is missing"
fi

# macOS shows it when it asks the user, in their language.
reason=NSLocalNetworkUsageDescription
grep -q "<key>$reason</key>" "$contents/Info.plist" ||
    complain "Info.plist does not say why the local network is reached"
for language in en fr es; do
    grep -qs "$reason" "$contents/Resources/$language.lproj/InfoPlist.strings" ||
        complain "$language.lproj does not say why the local network is reached"
done

licence() {
    [ -s "$contents/Resources/Licenses/$1.txt" ] ||
        complain "the licence $1.txt is missing"
}
for name in JetBrains-Mono Source-Code-Pro IBM-Plex-Mono Hack Roboto-Mono Inconsolata Fira-Mono Lucide MIT-Kerberos OpenSSL Rust-crates; do
    licence "$name"
done

# The update engine: a feed and the key that verifies it, nothing installed nor
# sent without the user.
feed=$(value SUFeedURL)
engine=
[ ! -d "$contents/Frameworks/Sparkle.framework" ] || engine=yes
if [ -n "$feed" ] || [ -n "$engine" ]; then
    [ -n "$engine" ] || complain "the update engine is missing"
    [ -n "$feed" ] || complain "Info.plist names no feed"
    case $feed in
    '' | https://*) ;;
    # A trial of updates serves its feed on this computer.
    http://127.0.0.1[:/]*)
        case $identifier in
        *.dev) ;;
        *) complain "the feed is not read over https: $feed" ;;
        esac
        ;;
    *) complain "the feed is not read over https: $feed" ;;
    esac
    [ -n "$(value SUPublicEDKey)" ] || complain "Info.plist has no key to verify updates"
    [ "$(value SUAllowsAutomaticUpdates)" = false ] ||
        complain "the engine would install updates on its own"
    [ "$(value SUEnableSystemProfiling)" = false ] ||
        complain "the engine would send a profile of the computer"
    [ "$(value SURequireSignedFeed)" = true ] ||
        complain "the engine would accept an unsigned feed"
    [ "$(value SUSignedFeedFailureExpirationInterval)" = 0 ] ||
        complain "the engine would end up accepting an unsigned feed"
    [ "$(value SUVerifyUpdateBeforeExtraction)" = true ] ||
        complain "the engine would unpack what it has not verified"
    licence Sparkle
elif [ "$identifier" = com.sgkterm.desktop ]; then
    complain "a published application must update itself"
fi

if [ "$failed" -ne 0 ]; then
    exit 1
fi
echo "ok: $app may be handed to others"
