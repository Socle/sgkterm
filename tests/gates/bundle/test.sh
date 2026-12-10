#!/bin/sh
# Proves that scripts/check-bundle.sh only accepts an application fit to be
# handed to others.
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/../../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export OTOOL="$root/tests/gates/bundle/otool"
export SGKTERM_BUILD_PATHS="/home/builder:/srv/checkout"

app=$work/SGKterm.app
contents=$app/Contents
engine=$contents/Frameworks/Sparkle.framework/Versions/B

# Makes a sound published application anew; each case then spoils one thing.
sound() {
    rm -rf "$app"
    mkdir -p "$contents/MacOS" "$contents/Frameworks" "$contents/PlugIns/krb5/tls" \
        "$contents/Resources/Licenses" "$engine/Resources"
    {
        echo '<plist><dict>'
        for entry in \
            'CFBundleIdentifier</key><string>com.sgkterm.desktop</string>' \
            'CFBundleName</key><string>SGKterm</string>' \
            'LSMinimumSystemVersion</key><string>26.0</string>' \
            'CFBundleIconFile</key><string>SGKterm</string>' \
            'NSLocalNetworkUsageDescription</key><string>Why</string>' \
            'SUFeedURL</key><string>https://example.test/appcast.xml</string>' \
            'SUPublicEDKey</key><string>c2FtcGxl</string>' \
            'SUAllowsAutomaticUpdates</key><false/>' \
            'SUEnableSystemProfiling</key><false/>' \
            'SURequireSignedFeed</key><true/>' \
            'SUSignedFeedFailureExpirationInterval</key><integer>0</integer>' \
            'SUVerifyUpdateBeforeExtraction</key><true/>'; do
            printf '    <key>%s\n' "$entry"
        done
        echo '</dict></plist>'
    } >"$contents/Info.plist"
    # What the engine runs, and a file of it that is no program.
    printf 'minos=12.0\n' >"$engine/Sparkle"
    printf 'minos=12.0\n' >"$engine/Autoupdate"
    chmod +x "$engine/Sparkle" "$engine/Autoupdate"
    echo words >"$engine/Resources/Info.plist"
    for spoken in en fr es; do
        mkdir -p "$contents/Resources/$spoken.lproj"
        echo 'NSLocalNetworkUsageDescription = "Why";' \
            >"$contents/Resources/$spoken.lproj/InfoPlist.strings"
    done
    echo picture >"$contents/Resources/SGKterm.icns"
    # The fake otool reads the version here; a program may require an older one.
    printf 'minos=11.0\n' >"$contents/MacOS/sgkterm"
    printf 'minos=26.0\n' >"$contents/Frameworks/libkrb5.dylib"
    printf 'minos=26.0\n' >"$contents/PlugIns/krb5/tls/k5tls.so"
    for carried in JetBrains-Mono Source-Code-Pro IBM-Plex-Mono Hack Roboto-Mono Inconsolata Fira-Mono Lucide MIT-Kerberos OpenSSL Rust-crates Sparkle; do
        echo licence >"$contents/Resources/Licenses/$carried.txt"
    done
}

check() {
    "$root/scripts/check-bundle.sh" "$@" "$app" 2>&1
}

fail() {
    echo "error: $1" >&2
    shift
    printf '%s\n' "$@" >&2
    exit 1
}

# accepted <description> [option...]
accepted() {
    description=$1
    shift
    output=$(check "$@") || fail "refused: $description" "$output"
    echo "ok: accepted, $description"
}

# refused <description> <text expected in the output>
refused() {
    description=$1
    expected=$2
    if output=$(check); then
        fail "accepted: $description" "$output"
    fi
    printf '%s\n' "$output" | grep -q -- "$expected" ||
        fail "refused for another reason: $description" "$output"
    echo "ok: refused, $description"
}

sound
accepted "an application of its own"

sound
printf 'at /home/builder/.cargo/registry/lib.rs\n' >>"$contents/MacOS/sgkterm"
refused "a folder of the build computer in the program" "MacOS/sgkterm names /home/builder"
accepted "the same, when paths are not looked for" --any-paths

sound
printf '\000/srv/checkout/prefix\000' >>"$contents/Frameworks/libkrb5.dylib"
refused "the checkout in a library" "libkrb5.dylib names /srv/checkout"

sound
printf 'minos=27.0\n' >"$contents/PlugIns/krb5/tls/k5tls.so"
refused "a plugin that asks for a newer macOS" "k5tls.so requires macOS 27.0"

sound
printf 'minos=26.1\n' >"$contents/Frameworks/libkrb5.dylib"
refused "a library that asks for a newer release" "libkrb5.dylib requires macOS 26.1"

sound
: >"$contents/MacOS/sgkterm"
refused "a program that names no version" "sgkterm names no minimum macOS"

for name in JetBrains-Mono Source-Code-Pro IBM-Plex-Mono Hack Roboto-Mono Inconsolata Fira-Mono Lucide MIT-Kerberos OpenSSL Rust-crates Sparkle; do
    sound
    rm "$contents/Resources/Licenses/$name.txt"
    refused "no licence of $name" "$name.txt is missing"
done

sound
rm "$contents/Resources/SGKterm.icns"
refused "no picture for the icon" "the icon SGKterm.icns is missing"

sound
grep -v CFBundleIconFile "$contents/Info.plist" >"$work/plist"
cp "$work/plist" "$contents/Info.plist"
refused "no icon announced" "Info.plist announces no icon"

sound
grep -v NSLocalNetworkUsageDescription "$contents/Info.plist" >"$work/plist"
cp "$work/plist" "$contents/Info.plist"
refused "no reason given for the local network" "Info.plist does not say why the local network"

for language in en fr es; do
    sound
    : >"$contents/Resources/$language.lproj/InfoPlist.strings"
    refused "the reason not given in $language" "$language.lproj does not say why"
done

# changed <expression>: rewrites Info.plist through sed.
changed() {
    sed "$1" "$contents/Info.plist" >"$work/plist"
    cp "$work/plist" "$contents/Info.plist"
}
# A build for trying, which need not be updated.
trial() {
    sound
    changed 's|com.sgkterm.desktop<|com.sgkterm.desktop.dev<|'
    changed '/<key>CFBundleName</s|>SGKterm<|>SGKterm Dev<|'
}
without_engine() {
    rm -r "$contents/Frameworks/Sparkle.framework" "$contents/Resources/Licenses/Sparkle.txt"
    changed '/<key>SU/d'
}

trial
without_engine
accepted "a trial build without update engine"

sound
without_engine
refused "a published application that cannot be updated" "a published application must update"

sound
rm -r "$contents/Frameworks/Sparkle.framework"
refused "a feed without the engine that reads it" "the update engine is missing"

sound
changed '/<key>SUFeedURL/d'
refused "an engine with no feed" "Info.plist names no feed"

sound
changed '/<key>SUPublicEDKey/d'
refused "no key to verify updates" "no key to verify updates"

sound
changed 's|<string>c2FtcGxl</string>|<string></string>|'
refused "an empty key" "no key to verify updates"

sound
changed 's|https://example.test|http://example.test|'
refused "a feed read in clear" "the feed is not read over https"

sound
changed 's|https://example.test|http://127.0.0.1:8123|'
refused "a published feed on this computer" "the feed is not read over https"

trial
changed 's|https://example.test|http://127.0.0.1:8123|'
accepted "a trial build whose feed is on this computer"

trial
changed 's|https://example.test|http://127.0.0.1.example.test|'
refused "a feed that only looks local" "the feed is not read over https"

for setting in 'SUAllowsAutomaticUpdates:would install updates on its own' \
    'SUEnableSystemProfiling:would send a profile of the computer' \
    'SURequireSignedFeed:would accept an unsigned feed' \
    'SUVerifyUpdateBeforeExtraction:would unpack what it has not verified'; do
    key=${setting%%:*}
    sound
    changed "/<key>$key</d"
    refused "$key left to the engine" "${setting#*:}"
    sound
    changed "/<key>$key</{s|<false/>|<other/>|;s|<true/>|<false/>|;s|<other/>|<true/>|;}"
    refused "$key reversed" "${setting#*:}"
done

sound
printf 'minos=27.0\n' >"$engine/Autoupdate"
refused "an engine that asks for a newer macOS" "Autoupdate requires macOS 27.0"

# What macOS calls the application, in its menu bar and elsewhere.
sound
changed '/<key>CFBundleName</s|>SGKterm<|>libkrb5.3.3.dylib<|'
refused "an application named after a library" "the application is not named SGKterm"

trial
changed '/<key>CFBundleName</s|>SGKterm Dev<|>SGKterm<|'
refused "a trial build that passes for the published one" "the application is not named SGKterm Dev"

sound
changed 's|com.sgkterm.desktop<|com.example.other<|'
refused "an identifier of another application" "is not one of SGKterm"

# By default the engine ends up accepting a feed whose signature keeps failing.
sound
changed '/<key>SUSignedFeedFailureExpirationInterval</d'
refused "a signature requirement that lapses by default" "would end up accepting an unsigned feed"

sound
changed '/<key>SUSignedFeedFailureExpirationInterval</s|>0<|>1728000<|'
refused "a signature requirement that lapses after a while" "would end up accepting an unsigned feed"
