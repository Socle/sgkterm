#!/bin/sh
# Builds the MIT Kerberos SGKterm embeds on macOS, with the OpenSSL its PKINIT
# plugin needs, into .kerberos/prefix. Linux builds use the system libraries.
# Does nothing when what is there was built by this very script.
# Usage: scripts/build-kerberos.sh
#
# The archives are those of the releases, checked against the fingerprints below.
# When a version changes, download its archive, check its signature, then write
# its fingerprint here.
set -eu

# renovate: datasource=github-tags depName=krb5/krb5 extractVersion=^krb5-(?<version>\d+\.\d+(\.\d+)?)-final$
KRB5_VERSION=1.22.3
KRB5_SHA256=fe90af8441ad9fa9b064b8e53077cefb782a96f8a68276b031dc54af1789ff0b
# renovate: datasource=github-releases depName=openssl/openssl extractVersion=^openssl-(?<version>.+)$
OPENSSL_VERSION=3.5.10
OPENSSL_SHA256=809c73022dfbda5dc7c6c6908cb838d59cbbace61c02f4e6b5cbf0b3c456ca03

if [ "$(uname -s)" != Darwin ]; then
    echo "error: only macOS embeds Kerberos; install libkrb5-dev elsewhere" >&2
    exit 1
fi

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
case $root in
*[[:space:]]*)
    echo "error: MIT Kerberos cannot be built under a path with spaces: $root" >&2
    exit 1
    ;;
esac
work=$root/.kerberos
prefix=$work/prefix
stamp=$prefix/.built
# Where the libraries believe they are installed, and so look for plugins and
# configuration files: only an administrator can create it. Never this folder,
# whose name tells the account, and which another computer would let anyone
# imitate.
installed=/Library/SGKterm/krb5
wanted=$(shasum -a 256 "$0" | cut -d' ' -f1)
if [ -f "$stamp" ] && [ "$(cat "$stamp")" = "$wanted" ]; then
    echo "Kerberos $KRB5_VERSION is already built in $prefix"
    exit 0
fi

# Keep any other Kerberos or OpenSSL of this computer out of the build.
PATH=/usr/bin:/bin:/usr/sbin:/sbin
export PATH
# The oldest macOS the libraries must run on.
export MACOSX_DEPLOYMENT_TARGET=26.0
jobs=$(sysctl -n hw.ncpu)

# fetch <file> <address> <fingerprint>
fetch() {
    file=$work/dl/$1
    if [ ! -f "$file" ]; then
        curl --fail --silent --show-error --location --proto '=https' --tlsv1.2 \
            --output "$file.part" "$2"
        mv "$file.part" "$file"
    fi
    if ! echo "$3  $file" | shasum -a 256 -c - >/dev/null; then
        echo "error: $1 is not the expected archive; delete $file" >&2
        exit 1
    fi
}

# quietly <log> <command...>: shows the end of the log when the command fails.
quietly() {
    log=$work/build/$1.log
    shift
    if ! "$@" >"$log" 2>&1; then
        grep -E 'error:|\*\*\*' "$log" | head -20 >&2 || true
        tail -20 "$log" >&2
        echo "error: see $log" >&2
        exit 1
    fi
}

mkdir -p "$work/dl"
fetch "openssl-$OPENSSL_VERSION.tar.gz" \
    "https://github.com/openssl/openssl/releases/download/openssl-$OPENSSL_VERSION/openssl-$OPENSSL_VERSION.tar.gz" \
    "$OPENSSL_SHA256"
fetch "krb5-$KRB5_VERSION.tar.gz" \
    "https://web.mit.edu/kerberos/dist/krb5/${KRB5_VERSION%.*}/krb5-$KRB5_VERSION.tar.gz" \
    "$KRB5_SHA256"

# lead <folder>: has every reference of the libraries under it to the installed
# place lead to that folder, where the build and the tests find them.
lead() {
    find "$1/lib" -type f \( -name '*.dylib' -o -name '*.so' \) | while IFS= read -r file; do
        case $file in
        *.dylib) install_name_tool -id "$1/lib/${file##*/}" "$file" 2>/dev/null ;;
        esac
        for needed in $(otool -L "$file" | sed '1d' | awk '{print $1}' | grep -F "$installed/" || true); do
            install_name_tool -change "$needed" "$1/${needed#"$installed/"}" "$file" 2>/dev/null
        done
        # Rewriting a file voids its signature, without which it is not run.
        codesign --force --sign - "$file" 2>/dev/null
    done
}

stage=$work/build/stage
staged=$stage$installed
# Room in the files for the longer names written by lead.
room=-Wl,-headerpad_max_install_names

rm -rf "$work/build" "$prefix"
mkdir -p "$work/build"
tar -xzf "$work/dl/openssl-$OPENSSL_VERSION.tar.gz" -C "$work/build"
tar -xzf "$work/dl/krb5-$KRB5_VERSION.tar.gz" -C "$work/build"

echo "Building OpenSSL $OPENSSL_VERSION"
cd "$work/build/openssl-$OPENSSL_VERSION"
# Its configuration is looked for in a folder only an administrator can create,
# never in this one, which another account could not be kept from imitating.
quietly openssl-configure ./Configure darwin64-arm64-cc shared no-tests no-docs "$room" \
    --prefix="$installed" --libdir=lib --openssldir=/Library/SGKterm/ssl
quietly openssl-make make -j"$jobs" build_libs
quietly openssl-install make install_dev DESTDIR="$stage"
lead "$staged"

echo "Building MIT Kerberos $KRB5_VERSION"
source=$work/build/krb5-$KRB5_VERSION/src
# libgssrpc needs secure_getenv, which libkrb5support provides on macOS (the
# change Homebrew applies).
sed -i '' 's/-lk5crypto $(COM_ERR_LIB)/-lk5crypto $(SUPPORT_LIB) $(COM_ERR_LIB)/' \
    "$source/lib/rpc/Makefile.in"
mkdir "$work/build/krb5"
cd "$work/build/krb5"
# --with-krb5-config=no keeps the defaults of macOS, such as the API: cache.
# Some messages name their source file: without the folder it was built in.
quietly krb5-configure "$source/configure" --prefix="$installed" --with-krb5-config=no \
    --without-system-verto --without-libedit --without-readline \
    --with-tls-impl=openssl LDFLAGS="-L$staged/lib $room" \
    CPPFLAGS="-I$staged/include -ffile-prefix-map=$work/build=/build"
quietly krb5-make make -j"$jobs"
quietly krb5-install make install DESTDIR="$stage"
# OpenSSL leads to the stage still: back to the installed place, then all of
# them to where they stay.
find "$staged/lib" -type f -name '*.dylib' | while IFS= read -r file; do
    for needed in $(otool -L "$file" | sed '1d' | awk '{print $1}' | grep -F "$staged/" || true); do
        install_name_tool -change "$needed" "$installed/${needed#"$staged/"}" "$file" 2>/dev/null
    done
done
find "$staged/lib" -type f -name '*.so' | while IFS= read -r file; do
    for needed in $(otool -L "$file" | sed '1d' | awk '{print $1}' | grep -F "$staged/" || true); do
        install_name_tool -change "$needed" "$installed/${needed#"$staged/"}" "$file" 2>/dev/null
    done
done
mv "$staged" "$prefix"
lead "$prefix"

# One-time passwords need the PKINIT plugin, built only when OpenSSL is found.
for file in lib/libkrb5.dylib lib/libgssapi_krb5.dylib lib/krb5/plugins/preauth/pkinit.so \
    include/krb5.h include/gssapi/gssapi.h; do
    if [ ! -e "$prefix/$file" ]; then
        echo "error: the build did not produce $file" >&2
        exit 1
    fi
done

# What is delivered with the application must carry these.
mkdir -p "$prefix/licenses"
cp "$work/build/openssl-$OPENSSL_VERSION/LICENSE.txt" "$prefix/licenses/OpenSSL.txt"
cp "$work/build/krb5-$KRB5_VERSION/NOTICE" "$prefix/licenses/MIT-Kerberos.txt"

cd "$root"
rm -rf "$work/build"
echo "$wanted" >"$stamp"
echo "Kerberos $KRB5_VERSION is built in $prefix"
