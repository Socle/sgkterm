#!/bin/sh
# Assembles the application with the Kerberos it embeds, its update engine and
# the licences of all it carries, signs it, and checks it may be handed to
# others.
# Usage: scripts/package-macos.sh [--debug | --publish]
#
# Without --publish it makes SGKtermDev.app, a build for trying changes, whose
# identifier, name and files are its own: it never touches those of the SGKterm
# in use. --publish makes SGKterm.app, to be given to its users.
#
# A release is built apart, in SGKTERM_BUILD_DIR or else in a folder of
# /private/var/tmp: the compiled shaders keep the name of the folder they were
# built in.
#
# A debug application is only a proof that it assembles: it names the folders it
# was built in.
#
# SGKTERM_SIGN_IDENTITY names a code signing certificate of the keychain. Without
# it the signature is ad hoc: the application opens on the Mac that built it, and
# its identity changes with every build. A Developer ID Application certificate,
# which --publish requires, signs with the hardened runtime and a secure
# timestamp, as Apple's notary service asks; the timestamp needs the network.
#
# SGKTERM_UPDATE_KEY, the public key that verifies updates, has the application
# carry the update engine; SGKTERM_UPDATE_FEED is the address it reads versions
# from. A published application needs the key and reads the published feed. A
# build for trying carries the engine only when given both, and may then read its
# feed from http://127.0.0.1 and announce the version SGKTERM_VERSION.
set -eu

bundle=SGKtermDev name="SGKterm Dev" identifier=com.sgkterm.desktop.dev
unset SGKTERM_PUBLISH
case ${1:-} in
'') profile=release flag=--release ;;
--debug) profile=debug flag= ;;
--publish)
    profile=release flag=--release
    bundle=SGKterm name=SGKterm identifier=com.sgkterm.desktop
    # Read as the program is compiled.
    SGKTERM_PUBLISH=1
    export SGKTERM_PUBLISH
    ;;
*)
    echo "usage: $0 [--debug | --publish]" >&2
    exit 2
    ;;
esac
refuse() {
    echo "error: $1" >&2
    exit 2
}
key=${SGKTERM_UPDATE_KEY:-}
feed=${SGKTERM_UPDATE_FEED:-}
announced=${SGKTERM_VERSION:-}
identity=${SGKTERM_SIGN_IDENTITY:--}
# Only such a certificate names the team the hardened runtime wants the
# application and its libraries to share.
case $identity in
"Developer ID Application: "*) hardened=yes ;;
*) hardened= ;;
esac
published_feed=https://github.com/Socle/sgkterm/releases/latest/download/appcast.xml
if [ "$bundle" = SGKterm ]; then
    [ -n "$key" ] || refuse "--publish needs SGKTERM_UPDATE_KEY: what is published must update"
    [ -z "$announced" ] || refuse "a published application keeps the version of the code"
    feed=${feed:-$published_feed}
    [ -n "$hardened" ] || refuse "--publish needs SGKTERM_SIGN_IDENTITY, a Developer ID Application certificate: other Macs block anything else"
elif [ -n "$key" ]; then
    [ -n "$feed" ] || refuse "an update engine needs SGKTERM_UPDATE_FEED"
elif [ -n "$feed" ]; then
    refuse "an update feed needs SGKTERM_UPDATE_KEY, which verifies it"
fi
if [ -n "$key" ]; then
    # An Ed25519 public key: 32 bytes in base64.
    printf '%s\n' "$key" | grep -Eqx '[A-Za-z0-9+/]{43}=' ||
        refuse "SGKTERM_UPDATE_KEY is not a public key"
    # Nothing that Info.plist would read as markup.
    address='[A-Za-z0-9._~:/?=%-]+'
    local_feed=
    if [ "$bundle" != SGKterm ] &&
        printf '%s\n' "$feed" | grep -Eqx "http://127\.0\.0\.1(:[0-9]+)?/$address"; then
        local_feed=yes
    elif ! printf '%s\n' "$feed" | grep -Eqx "https://$address"; then
        refuse "the feed must be read over https: $feed"
    fi
fi
# The engine compares versions number by number.
if [ -n "$announced" ]; then
    printf '%s\n' "$announced" | grep -Eqx '[0-9]+\.[0-9]+\.[0-9]+' ||
        refuse "SGKTERM_VERSION is not a version such as 1.2.3: $announced"
fi
# For the tests of what is refused above.
if [ -n "${SGKTERM_PACKAGE_CHECK_ONLY:-}" ]; then
    echo "updates: ${feed:-none}"
    echo "signature: $([ -n "$hardened" ] && echo "hardened runtime" || echo plain)"
    exit 0
fi

if [ "$(uname -s)" != Darwin ]; then
    echo "error: only macOS applications are assembled" >&2
    exit 1
fi
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"
prefix=${SGKTERM_KRB5_PREFIX:-$root/.kerberos/prefix}

target=$root/target
if [ "$profile" = release ]; then
    target=${SGKTERM_BUILD_DIR:-/private/var/tmp/sgkterm-build-$(id -u)}
    mkdir -p -m 700 "$target"
    # What is built there ends up signed: nobody else may have made the folder.
    if [ ! -O "$target" ] || [ -L "$target" ]; then
        echo "error: $target is not a folder of yours" >&2
        exit 1
    fi
    CARGO_TARGET_DIR=$target
    export CARGO_TARGET_DIR
    # Neither the home of whoever builds, which tells their account, nor this
    # folder goes into the program. The last prefix that fits wins.
    cargo_home=${CARGO_HOME:-$HOME/.cargo}
    separator=$(printf '\037')
    CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=/home$separator--remap-path-prefix=$cargo_home=/cargo$separator--remap-path-prefix=$root=/sgkterm"
    # The same for the C sources some crates compile.
    CFLAGS="-ffile-prefix-map=$cargo_home=/cargo -ffile-prefix-map=$root=/sgkterm"
    CXXFLAGS=$CFLAGS
    export CARGO_ENCODED_RUSTFLAGS CFLAGS CXXFLAGS
fi
# shellcheck disable=SC2086
cargo build --locked $flag --package sgkterm-app
version=$(cargo pkgid --package sgkterm-app | sed 's/.*[#@]//')
version=${announced:-$version}
[ -z "$key" ] || scripts/fetch-sparkle.sh

app=$root/target/$profile/$bundle.app
contents=$app/Contents
rm -rf "$app"
mkdir -p "$contents/MacOS" "$contents/Frameworks" "$contents/Resources/Licenses"
cp "$target/$profile/sgkterm" "$contents/MacOS/sgkterm"
# What an agent runs to reach the application: it sits beside it.
cp "$target/$profile/sgkterm-mcp" "$contents/MacOS/sgkterm-mcp"
cp "$prefix"/licenses/* "$contents/Resources/Licenses/"
cp LICENSE "$contents/Resources/Licenses/SGKterm.txt"
cp crates/sgkterm-app/assets/fonts/OFL.txt "$contents/Resources/Licenses/JetBrains-Mono.txt"
cp crates/sgkterm-app/assets/fonts/SourceCodePro-LICENSE.md "$contents/Resources/Licenses/Source-Code-Pro.txt"
cp crates/sgkterm-app/assets/fonts/IBMPlexMono-LICENSE.txt "$contents/Resources/Licenses/IBM-Plex-Mono.txt"
cp crates/sgkterm-app/assets/fonts/Hack-LICENSE.md "$contents/Resources/Licenses/Hack.txt"
cp crates/sgkterm-app/assets/fonts/RobotoMono-OFL.txt "$contents/Resources/Licenses/Roboto-Mono.txt"
cp crates/sgkterm-app/assets/fonts/Inconsolata-OFL.txt "$contents/Resources/Licenses/Inconsolata.txt"
cp crates/sgkterm-app/assets/fonts/FiraMono-LICENSE.txt "$contents/Resources/Licenses/Fira-Mono.txt"
cp crates/sgkterm-app/assets/icons/LICENSE "$contents/Resources/Licenses/Lucide.txt"
cp crates/sgkterm-app/assets/icon/SGKterm.icns "$contents/Resources/SGKterm.icns"
metadata=$target/$profile/metadata.json
cargo metadata --locked --format-version 1 --filter-platform aarch64-apple-darwin >"$metadata"
scripts/third-party-licenses.sh "$metadata" sgkterm-app >"$contents/Resources/Licenses/Rust-crates.txt"
# What one-time passwords need, and the transport of a KDC proxy.
for plugin in preauth/otp preauth/pkinit preauth/spake tls/k5tls; do
    mkdir -p "$contents/PlugIns/krb5/${plugin%/*}"
    cp "$prefix/lib/krb5/plugins/$plugin.so" "$contents/PlugIns/krb5/$plugin.so"
done

# The libraries of the embedded build a file needs, by their path there.
needs() {
    otool -L "$1" | sed '1d' | awk '{print $1}' | grep -F -- "$prefix/lib/" || true
}
# Copies into the application every library a file needs, and what they need.
carry() {
    for needed in $(needs "$1"); do
        library=${needed##*/}
        if [ ! -f "$contents/Frameworks/$library" ]; then
            cp "$needed" "$contents/Frameworks/$library"
            chmod u+w "$contents/Frameworks/$library"
            carry "$contents/Frameworks/$library"
        fi
    done
}
# What was built here: the update engine comes ready, and is handled apart.
code() {
    find "$contents/Frameworks" "$contents/PlugIns" -type f ! -path '*.framework/*'
    echo "$contents/MacOS/sgkterm"
    echo "$contents/MacOS/sgkterm-mcp"
}
case $root in
*[[:space:]]*)
    echo "error: cannot assemble under a path with spaces: $root" >&2
    exit 1
    ;;
esac
for file in $(code); do
    carry "$file"
done
# The debug symbols name the object files they came from.
for file in $(code); do
    strip -S "$file" 2>/dev/null
done

# Every reference now leads inside the application.
inside=@executable_path/../Frameworks
for file in $(code); do
    case $file in
    *.dylib) install_name_tool -id "$inside/${file##*/}" "$file" 2>/dev/null ;;
    esac
    for needed in $(needs "$file"); do
        install_name_tool -change "$needed" "$inside/${needed##*/}" "$file" 2>/dev/null
    done
done

engine=$contents/Frameworks/Sparkle.framework
settings=
if [ -n "$key" ]; then
    release=${SGKTERM_SPARKLE_DIR:-$root/.sparkle}/release
    ditto "$release/Sparkle.framework" "$engine"
    # Its services are for applications confined to a sandbox, and its headers
    # for those that build against it.
    for part in XPCServices Headers PrivateHeaders Modules; do
        rm -rf "${engine:?}/$part" "$engine/Versions/B/$part"
    done
    cp "$release/LICENSE" "$contents/Resources/Licenses/Sparkle.txt"
    # Nothing is installed without the user, and nothing but the request of the
    # feed leaves the computer. The feed and what it announces are both signed.
    settings="<key>SUFeedURL</key><string>$feed</string>
    <key>SUPublicEDKey</key><string>$key</string>
    <key>SUEnableAutomaticChecks</key><true/>
    <key>SUScheduledCheckInterval</key><integer>43200</integer>
    <key>SUAllowsAutomaticUpdates</key><false/>
    <key>SUEnableSystemProfiling</key><false/>
    <key>SURequireSignedFeed</key><true/>
    <key>SUSignedFeedFailureExpirationInterval</key><integer>0</integer>
    <key>SUVerifyUpdateBeforeExtraction</key><true/>"
    if [ -n "$local_feed" ]; then
        settings="$settings
    <key>NSAppTransportSecurity</key><dict><key>NSAllowsLocalNetworking</key><true/></dict>"
    fi
fi

cat >"$contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key><string>en</string>
    <key>CFBundleExecutable</key><string>sgkterm</string>
    <key>CFBundleIconFile</key><string>SGKterm</string>
    <key>CFBundleIdentifier</key><string>$identifier</string>
    <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
    <key>CFBundleName</key><string>$name</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>LSMinimumSystemVersion</key><string>26.0</string>
    <key>LSMultipleInstancesProhibited</key><true/>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSLocalNetworkUsageDescription</key><string>SGKterm connects to the servers you choose, including those of your local network.</string>
    <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
    $settings
</dict>
</plist>
PLIST
plutil -lint "$contents/Info.plist" >/dev/null
# The same reason in the language of the user, which also has macOS speak it in
# its own entries of the menus.
for language in en fr es; do
    case $language in
    en) reason="SGKterm connects to the servers you choose, including those of your local network." ;;
    fr) reason="SGKterm se connecte aux serveurs que vous choisissez, ceux de votre réseau local compris." ;;
    es) reason="SGKterm se conecta a los servidores que usted elige, incluidos los de su red local." ;;
    esac
    mkdir -p "$contents/Resources/$language.lproj"
    printf 'NSLocalNetworkUsageDescription = "%s";\n' "$reason" \
        >"$contents/Resources/$language.lproj/InfoPlist.strings"
done

# sign <path>: no entitlement is asked for, so none is given.
sign() {
    if ! said=$(codesign --force --sign "$identity" \
        ${hardened:+--options runtime --timestamp} "$1" 2>&1); then
        printf '%s\n' "$said" >&2
        echo "error: $1 could not be signed" >&2
        exit 1
    fi
}
# Rewriting a file voids its signature: the inside first, then the whole.
for file in $(code); do
    if [ "$file" != "$contents/MacOS/sgkterm" ]; then
        sign "$file"
    fi
done
if [ -n "$key" ]; then
    for part in Versions/B/Autoupdate Versions/B/Updater.app ""; do
        sign "$engine${part:+/$part}"
    done
fi
sign "$app"
codesign --verify --deep --strict "$app"

for file in $(code); do
    if otool -L "$file" | sed '1d' | grep -q -F -- "$prefix/"; then
        echo "error: $file still refers to the build of Kerberos" >&2
        exit 1
    fi
done
"$contents/MacOS/sgkterm" --version
if [ "$profile" = release ]; then
    scripts/check-bundle.sh "$app"
else
    scripts/check-bundle.sh --any-paths "$app"
fi
[ -z "$hardened" ] || scripts/check-signature.sh "$app"
echo "ok: $app is assembled and signed ($([ "$identity" = - ] && echo "ad hoc" || echo "$identity"))"
