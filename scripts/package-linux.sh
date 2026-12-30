#!/bin/sh
# Makes the Linux packages (.deb and .rpm) of the application, the signed
# repositories of both families, and proves that machines with nothing on them
# install it, update it and remove it from those repositories.
#
# Usage: scripts/package-linux.sh build [--binary PATH]
#        scripts/package-linux.sh repo
#        scripts/package-linux.sh check [--binary PATH]
#
#   build  Packs the program (target/linux-release/sgkterm unless --binary tells
#          another) in target/dist-linux/<version>: a .deb and an .rpm for the
#          architecture of the machine. The libraries they depend on are read
#          from the program itself. SGKTERM_VERSION replaces the version of the
#          workspace; SGKTERM_MAINTAINER ("Name <address>") names who answers
#          for the packages.
#   repo   Puts every package of target/dist-linux/* in the repositories of
#          target/dist-linux/repo (apt/, rpm/) and signs them: the packages of
#          the rpm family one by one, the lists of both. The key is that of
#          SGKTERM_REPO_KEY (a fingerprint) in the keyring folder GNUPGHOME of
#          this machine, which is only ever read: it is never copied nor kept.
#          SGKTERM_REPO_PASSPHRASE_FILE holds its passphrase, if it has one.
#          SGKTERM_REPO_URL, where the repository will be, fills the files to
#          give to users. A maintainer left as the default is refused.
#          SGKTERM_REPO_BASE, a clone of the published repository inside this
#          folder (not in target/dist-linux), lets the rpm packages already
#          published and signed by the key stay byte for byte as they are: only
#          the new ones are signed, so that pushing sends only what changed.
#          SGKTERM_REPO_KEEP, the versions to keep (such as "0.7.0 0.8.0"),
#          needs that base: the packages of those versions that the base holds
#          are taken from it, so that they need not be downloaded again, and the
#          base's other versions are dropped. What is in target/dist-linux is
#          always taken. A version found nowhere is an error.
#          Before it ends, the command checks the repository it made: its
#          packages are those asked for and no other, its lists are signed and
#          tell the truth, every rpm is signed by the key.
#   check  Makes two versions of the packages signed by a key made for the
#          occasion, in a repository of its own, and has each supported release
#          (scripts/linux-releases.sh), with nothing on it, install the first, update to the second,
#          refuse a list that was changed, and remove it. Nothing of the real key
#          is used. It leaves nothing in target/dist-linux.
set -eu

image=sgkterm-package
unsigned_maintainer='SGKterm <noreply@invalid>'

# --- Inside the container --------------------------------------------------

# The libraries a program asks of Debian, as dpkg-shlibdeps reads them.
debian_depends() {
    scratch=$(mktemp -d)
    mkdir "$scratch/debian"
    printf 'Source: sgkterm\n\nPackage: sgkterm\nArchitecture: any\n' >"$scratch/debian/control"
    (cd "$scratch" && dpkg-shlibdeps -O "-e$1") 2>/dev/null | sed -n 's/^shlibs:Depends=//p'
    rm -rf "$scratch"
}

# Lays the files of the package under a folder.
lay() {
    stage=$1
    binary=$2
    install -D -m 0755 "$binary" "$stage/usr/bin/sgkterm"
    strip --strip-unneeded "$stage/usr/bin/sgkterm"
    # What an agent runs to reach the application, built beside it.
    install -D -m 0755 "$(dirname "$binary")/sgkterm-mcp" "$stage/usr/bin/sgkterm-mcp"
    strip --strip-unneeded "$stage/usr/bin/sgkterm-mcp"
    install -D -m 0644 packaging/linux/com.sgkterm.desktop.desktop \
        "$stage/usr/share/applications/com.sgkterm.desktop.desktop"
    install -D -m 0644 crates/sgkterm-app/assets/icon/mark-light.svg \
        "$stage/usr/share/icons/hicolor/scalable/apps/com.sgkterm.desktop.svg"
    doc=$stage/usr/share/doc/sgkterm
    install -d -m 0755 "$doc"
    printf 'SGKterm is under the Mozilla Public License 2.0, in LICENSE.txt of this folder.\n\nWhat it carries keeps its own licence, whose text is in the other files of this folder.\n' >"$doc/copyright"
    install -m 0644 LICENSE "$doc/LICENSE.txt"
    install -m 0644 target/linux-release/Rust-crates.txt "$doc/Rust-crates.txt"
    install -m 0644 crates/sgkterm-app/assets/fonts/OFL.txt "$doc/JetBrains-Mono.txt"
    install -m 0644 crates/sgkterm-app/assets/fonts/SourceCodePro-LICENSE.md "$doc/Source-Code-Pro.txt"
    install -m 0644 crates/sgkterm-app/assets/fonts/IBMPlexMono-LICENSE.txt "$doc/IBM-Plex-Mono.txt"
    install -m 0644 crates/sgkterm-app/assets/fonts/Hack-LICENSE.md "$doc/Hack.txt"
    install -m 0644 crates/sgkterm-app/assets/fonts/RobotoMono-OFL.txt "$doc/Roboto-Mono.txt"
    install -m 0644 crates/sgkterm-app/assets/fonts/Inconsolata-OFL.txt "$doc/Inconsolata.txt"
    install -m 0644 crates/sgkterm-app/assets/fonts/FiraMono-LICENSE.txt "$doc/Fira-Mono.txt"
    install -m 0644 crates/sgkterm-app/assets/icons/LICENSE "$doc/Lucide.txt"
}

build_inside() {
    version=$SGKTERM_VERSION
    binary=$SGKTERM_BINARY
    maintainer=${SGKTERM_MAINTAINER:-$unsigned_maintainer}
    arch=$(dpkg --print-architecture)
    out=target/dist-linux/$version
    mkdir -p "$out"
    work=$(mktemp -d)
    trap 'rm -rf "$work"' EXIT

    # The Debian family.
    lay "$work/deb" "$binary"
    depends=$(debian_depends "$work/deb/usr/bin/sgkterm")
    [ -n "$depends" ] || {
        echo "error: no library read from $binary" >&2
        exit 1
    }
    size=$(du -sk "$work/deb" | cut -f1)
    mkdir "$work/deb/DEBIAN"
    {
        printf 'Package: sgkterm\nVersion: %s\nArchitecture: %s\n' "$version" "$arch"
        printf 'Maintainer: %s\nSection: net\nPriority: optional\nInstalled-Size: %s\n' "$maintainer" "$size"
        printf 'Depends: %s, krb5-pkinit, curl\nRecommends: libwayland-client0, libfontconfig1, libnotify-bin\n' "$depends"
        printf 'Description: SSH client with Kerberos, for many servers\n'
        printf ' SGKterm opens SSH sessions, transfers files over SFTP and manages\n'
        printf ' many servers. Kerberos tickets are used where the servers ask for them.\n'
    } >"$work/deb/DEBIAN/control"
    dpkg-deb --build --root-owner-group -Zxz "$work/deb" "$out/sgkterm_${version}_${arch}.deb" >/dev/null

    # The rpm family.
    lay "$work/rpm" "$binary"
    mkdir -p "$work/top/BUILD" "$work/top/RPMS"
    cat >"$work/sgkterm.spec" <<SPEC
%global debug_package %{nil}
%global __os_install_post %{nil}
%define _build_id_links none
Name: sgkterm
Version: $version
Release: 1
Summary: SSH client with Kerberos, for many servers
License: MPL-2.0
Packager: $maintainer
Requires: krb5-pkinit
Requires: curl
Recommends: libwayland-client
Recommends: fontconfig
Recommends: libnotify
%description
SGKterm opens SSH sessions, transfers files over SFTP and manages many
servers. Kerberos tickets are used where the servers ask for them.
%install
mkdir -p %{buildroot}
cp -a $work/rpm/. %{buildroot}/
%files
%defattr(-,root,root,-)
/usr/bin/sgkterm
/usr/bin/sgkterm-mcp
/usr/share/applications/com.sgkterm.desktop.desktop
/usr/share/icons/hicolor/scalable/apps/com.sgkterm.desktop.svg
/usr/share/doc/sgkterm
SPEC
    # Nothing is installed here: the database of the machine is not wanted.
    rpmbuild -bb --define "_topdir $work/top" --define "_dbpath $work/db" \
        "$work/sgkterm.spec" >"$work/rpmbuild.log" 2>&1 || {
        cat "$work/rpmbuild.log" >&2
        exit 1
    }
    find "$work/top/RPMS" -name '*.rpm' -exec cp {} "$out/" \;
    ls "$out"
}

repo_inside() {
    key=${SGKTERM_REPO_KEY:?SGKTERM_REPO_KEY names the signing key}
    base=${SGKTERM_REPO_URL:-https://REPLACE-WITH-THE-ADDRESS-OF-THE-REPOSITORY}
    repo=target/dist-linux/repo
    gpg_options=--batch
    [ -z "${SGKTERM_REPO_PASSPHRASE_FILE:-}" ] ||
        gpg_options="--batch --pinentry-mode loopback --passphrase-file $SGKTERM_REPO_PASSPHRASE_FILE"
    sign() { gpg $gpg_options --yes --local-user "$key" "$@"; }

    debs=$(find target/dist-linux -path target/dist-linux/repo -prune -o -name '*.deb' -print)
    rpms=$(find target/dist-linux -path target/dist-linux/repo -prune -o -name '*.rpm' -print)
    if [ -n "${SGKTERM_REPO_KEEP:-}" ]; then
        [ -n "${SGKTERM_REPO_BASE:-}" ] || {
            echo "error: SGKTERM_REPO_KEEP needs SGKTERM_REPO_BASE" >&2
            exit 2
        }
        for version in $SGKTERM_REPO_KEEP; do
            printf '%s\n' "$version" | grep -Eqx '[0-9]+\.[0-9]+\.[0-9]+' || {
                echo "error: $version is not a version such as 1.2.3" >&2
                exit 2
            }
            found=$(printf '%s\n%s\n' "$debs" "$rpms" | grep -cE "/sgkterm[_-]$version[_-]" || true)
            # Those of the base that target/dist-linux does not already bring.
            for package in "$SGKTERM_REPO_BASE"/apt/pool/main/sgkterm_"$version"_*.deb \
                "$SGKTERM_REPO_BASE"/rpm/sgkterm-"$version"-*.rpm; do
                [ -f "$package" ] || continue
                found=$((found + 1))
                [ -z "$(find target/dist-linux -path target/dist-linux/repo -prune -o -name "$(basename "$package")" -print)" ] ||
                    continue
                case $package in
                *.deb) debs="$debs
$package" ;;
                *) rpms="$rpms
$package" ;;
                esac
            done
            [ "$found" -gt 0 ] || {
                echo "error: no package of $version in target/dist-linux nor in the base" >&2
                exit 1
            }
        done
    fi
    [ -n "$debs$rpms" ] || {
        echo "error: no package in target/dist-linux" >&2
        exit 1
    }
    for package in $debs; do
        if [ "$(dpkg-deb -f "$package" Maintainer)" = "$unsigned_maintainer" ]; then
            echo "error: $package names no maintainer (SGKTERM_MAINTAINER)" >&2
            exit 2
        fi
    done

    rm -rf "$repo"
    mkdir -p "$repo/apt/pool/main" "$repo/rpm"
    # What rpm needs to tell whether a package is signed by this key.
    rpmdb=$(mktemp -d)
    trap 'rm -rf "$rpmdb"' EXIT
    gpg --batch --export --armor "$key" >"$rpmdb/key.asc"
    [ -s "$rpmdb/key.asc" ] || {
        echo "error: the key $key is not in the keyring" >&2
        exit 1
    }
    rpmkeys --dbpath "$rpmdb/db" --import "$rpmdb/key.asc"
    rpm_signed() { rpmkeys --dbpath "$rpmdb/db" --checksig "$1" 2>&1 | grep -q 'signatures OK'; }
    # The digest of what a package holds, whoever signed it.
    rpm_header() { rpm --dbpath "$rpmdb/db" -qp --qf '%{SHA256HEADER}' "$1" 2>/dev/null; }
    # Of the apt family.
    architectures=
    for package in $debs; do
        cp "$package" "$repo/apt/pool/main/"
        architectures="$architectures $(dpkg-deb -f "$package" Architecture)"
    done
    architectures=$(printf '%s\n' $architectures | sort -u | tr '\n' ' ')
    if [ -n "$debs" ]; then
        (
            cd "$repo/apt"
            for arch in $architectures; do
                mkdir -p "dists/stable/main/binary-$arch"
                apt-ftparchive --arch "$arch" packages pool/main >"dists/stable/main/binary-$arch/Packages"
                gzip -9 -k "dists/stable/main/binary-$arch/Packages"
            done
            apt-ftparchive \
                -o APT::FTPArchive::Release::Origin=SGKterm \
                -o APT::FTPArchive::Release::Label=SGKterm \
                -o APT::FTPArchive::Release::Suite=stable \
                -o APT::FTPArchive::Release::Codename=stable \
                -o "APT::FTPArchive::Release::Architectures=$architectures" \
                -o APT::FTPArchive::Release::Components=main \
                release dists/stable >dists/stable/Release
        )
        sign --clearsign -o "$repo/apt/dists/stable/InRelease" "$repo/apt/dists/stable/Release"
        sign --detach-sign --armor -o "$repo/apt/dists/stable/Release.gpg" "$repo/apt/dists/stable/Release"
    fi
    # Of the rpm family: each package, then the list of them. A package that is
    # already published and signed by this key is kept as it is, byte for byte:
    # signing it again would change it, and so the next push would send it
    # again. Only what is new is signed.
    if [ -n "$rpms" ]; then
        for package in $rpms; do
            name=$(basename "$package")
            published=
            [ -z "${SGKTERM_REPO_BASE:-}" ] || published=$SGKTERM_REPO_BASE/rpm/$name
            if [ -n "$published" ] && [ -f "$published" ] && rpm_signed "$published" &&
                [ "$(rpm_header "$published")" = "$(rpm_header "$package")" ]; then
                cp "$published" "$repo/rpm/$name"
            elif rpm_signed "$package"; then
                cp "$package" "$repo/rpm/$name"
            else
                cp "$package" "$repo/rpm/$name"
                rpmsign --addsign --define "_gpg_name $key" \
                    --define "__gpg_sign_cmd %{__gpg} gpg $gpg_options --no-verbose --no-armor --no-secmem-warning -u \"%{_gpg_name}\" -sbo %{__signature_filename} --digest-algo sha256 %{__plaintext_filename}" \
                    "$repo/rpm/$name" >/dev/null
            fi
        done
        createrepo_c --quiet "$repo/rpm"
        sign --detach-sign --armor -o "$repo/rpm/repodata/repomd.xml.asc" "$repo/rpm/repodata/repomd.xml"
    fi
    # What the application reads to tell that a newer version is served: the
    # highest of those the repository holds.
    for package in $debs; do
        dpkg-deb -f "$package" Version
    done >"$rpmdb/versions"
    for package in $rpms; do
        rpm --dbpath "$rpmdb/db" -qp --qf '%{VERSION}\n' "$package" 2>/dev/null
    done >>"$rpmdb/versions"
    sed 's/-[^-]*$//' "$rpmdb/versions" | sort -V | tail -1 >"$repo/latest"
    # What users are given.
    gpg --batch --export "$key" >"$repo/sgkterm.gpg"
    gpg --batch --export --armor "$key" >"$repo/sgkterm.asc"
    [ -s "$repo/sgkterm.gpg" ] || {
        echo "error: the key $key is not in the keyring" >&2
        exit 1
    }
    # GitHub Pages forgets a domain of its own unless the repository names it.
    host=${base#https://}
    host=${host%%/*}
    case $host in
    *.github.io | REPLACE-*) ;;
    *) printf '%s\n' "$host" >"$repo/CNAME" ;;
    esac
    touch "$repo/.nojekyll"
    fingerprint=$(gpg --batch --with-colons --list-keys "$key" | sed -n 's/^fpr:::::::::\([0-9A-F]*\):$/\1/p' | head -1)
    scripts/linux-releases.sh page "$base" "$fingerprint" >"$repo/index.html"
    cat >"$repo/sgkterm.sources" <<SOURCES
Types: deb
URIs: $base/apt
Suites: stable
Components: main
Signed-By: /etc/apt/keyrings/sgkterm.gpg
SOURCES
    cat >"$repo/sgkterm.repo" <<REPO
[sgkterm]
name=SGKterm
baseurl=$base/rpm
enabled=1
gpgcheck=1
repo_gpgcheck=1
gpgkey=$base/sgkterm.asc
REPO
    verify_repo "$repo" "$key" "$rpmdb" "$debs" "$rpms"
    printf 'The repositories are in %s\n' "$repo"
}

# What a user's machine would check, checked here before anything is sent: every
# package asked for is there and nothing else, the lists tell the truth about the
# files and are signed, every rpm is signed by the key.
verify_repo() {
    repo=$1 key=$2 rpmdb=$3 debs=$4 rpms=$5
    fail() {
        echo "error: the repository is wrong: $1" >&2
        exit 1
    }
    wanted=$(for package in $debs $rpms; do basename "$package"; done | sort)
    found=$(cd "$repo" && find apt/pool rpm -type f \( -name '*.deb' -o -name '*.rpm' \) -exec basename {} \; | sort)
    [ "$wanted" = "$found" ] || fail "its packages are not those asked for"
    grep -q -x '[0-9][0-9.]*' "$repo/latest" || fail "latest is not a version"
    if [ -n "$debs" ]; then
        gpg --batch --verify "$repo/apt/dists/stable/InRelease" 2>/dev/null || fail "InRelease is not signed by the key"
        gpg --batch --verify "$repo/apt/dists/stable/Release.gpg" "$repo/apt/dists/stable/Release" 2>/dev/null ||
            fail "Release.gpg does not match Release"
        # Each file Release lists has the size and the digest it gives.
        (
            cd "$repo/apt/dists/stable"
            awk '/^SHA256:/ {on=1; next} /^[^ ]/ {on=0} on' Release | while read -r sum size file; do
                # It lists itself, as it was before it was written.
                [ -n "$file" ] && [ "$file" != Release ] || continue
                [ "$(wc -c <"$file")" -eq "$size" ] && [ "$(sha256sum "$file" | cut -d' ' -f1)" = "$sum" ] ||
                    fail "Release is wrong about $file"
            done
        ) || exit 1
        # Each package Packages lists is in the pool, with its digest.
        for list in "$repo"/apt/dists/stable/main/binary-*/Packages; do
            awk '/^Filename:/ {f=$2} /^SHA256:/ {print $2, f}' "$list" | while read -r sum file; do
                [ "$(sha256sum "$repo/apt/$file" | cut -d' ' -f1)" = "$sum" ] || fail "$list is wrong about $file"
            done
        done || exit 1
    fi
    if [ -n "$rpms" ]; then
        gpg --batch --verify "$repo/rpm/repodata/repomd.xml.asc" "$repo/rpm/repodata/repomd.xml" 2>/dev/null ||
            fail "repomd.xml is not signed by the key"
        for package in "$repo"/rpm/*.rpm; do
            rpmkeys --dbpath "$rpmdb/db" --checksig "$package" 2>&1 | grep -q 'signatures OK' ||
                fail "$(basename "$package") is not signed by the key"
        done
        # repomd.xml names each list by its digest, which is also the start of the
        # file's name.
        for list in "$repo"/rpm/repodata/*-*.xml*; do
            [ "$(sha256sum "$list" | cut -d' ' -f1)" = "$(basename "$list" | cut -d- -f1)" ] ||
                fail "$(basename "$list") is not what its name says"
            grep -q "href=\"repodata/$(basename "$list")\"" "$repo/rpm/repodata/repomd.xml" ||
                fail "repomd.xml does not name $(basename "$list")"
        done
    fi
}

# --- On the machine --------------------------------------------------------

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"

if [ "${1:-}" = --inside ]; then
    shift
    case $1 in
    build) build_inside ;;
    repo) repo_inside ;;
    esac
    exit
fi

command=${1:-}
[ $# -eq 0 ] || shift
binary=target/linux-release/sgkterm
while [ $# -gt 0 ]; do
    case $1 in
    --binary)
        binary=${2:?--binary needs a path}
        shift 2
        ;;
    *)
        echo "usage: $0 build|repo|check [--binary PATH]" >&2
        exit 2
        ;;
    esac
done
case $command in build | repo | check) ;; *)
    echo "usage: $0 build|repo|check [--binary PATH]" >&2
    exit 2
    ;;
esac

docker build --quiet --tag "$image" --file tools/package.Dockerfile tools >/dev/null

version=${SGKTERM_VERSION:-$(cargo pkgid --package sgkterm-app | sed 's/.*[#@]//')}
printf '%s\n' "$version" | grep -Eqx '[0-9]+\.[0-9]+\.[0-9]+' || {
    echo "error: $version is not a version such as 1.2.3" >&2
    exit 2
}

# Runs this script inside the container, as the user of this machine.
inside() {
    docker run --rm --user "$(id -u):$(id -g)" --env HOME=/tmp/home \
        --env SGKTERM_VERSION --env SGKTERM_MAINTAINER --env SGKTERM_REPO_KEY \
        --env SGKTERM_REPO_URL --env SGKTERM_REPO_PASSPHRASE_FILE --env GNUPGHOME --env SGKTERM_REPO_BASE --env SGKTERM_REPO_KEEP \
        --volume "$root:/work" --workdir /work \
        "$@"
}

# The licences of what the program carries, read where its crates are: on Linux
# here, elsewhere in the toolchain container.
licences() {
    mkdir -p target/linux-release
    if [ "$(uname -s)" = Linux ]; then
        cargo metadata --locked --format-version 1 \
            --filter-platform "$(rustc -vV | sed -n 's/^host: //p')" >target/linux-release/metadata.json
        scripts/third-party-licenses.sh target/linux-release/metadata.json sgkterm-app \
            >target/linux-release/Rust-crates.txt
        return
    fi
    scripts/in-docker.sh sh -c '
        cargo metadata --locked --format-version 1 \
            --filter-platform "$(rustc -vV | sed -n "s/^host: //p")" >/tmp/metadata.json &&
        scripts/third-party-licenses.sh /tmp/metadata.json sgkterm-app \
            >/work/target/linux-release/Rust-crates.txt'
}

case $command in
build)
    [ -f "$binary" ] || {
        echo "error: $binary does not exist: build it with cargo build --release in the toolchain container" >&2
        exit 2
    }
    licences
    SGKTERM_VERSION=$version inside --env SGKTERM_BINARY="$binary" "$image" \
        scripts/package-linux.sh --inside build
    ;;
repo)
    : "${SGKTERM_REPO_KEY:?SGKTERM_REPO_KEY names the signing key}"
    : "${GNUPGHOME:?GNUPGHOME names the folder of the keyring}"
    keyring=$GNUPGHOME
    [ -d "$keyring" ] || {
        echo "error: $keyring is not a folder" >&2
        exit 2
    }
    # The passphrase is read from a file of this machine, which the container
    # sees only at a place of its own.
    passphrase=${SGKTERM_REPO_PASSPHRASE_FILE:-}
    set --
    if [ -n "$passphrase" ]; then
        [ -f "$passphrase" ] || {
            echo "error: $passphrase is not a file" >&2
            exit 2
        }
        passphrase=$(CDPATH='' cd -- "$(dirname -- "$passphrase")" && pwd)/$(basename -- "$passphrase")
        set -- --volume "$passphrase:/passphrase:ro"
        SGKTERM_REPO_PASSPHRASE_FILE=/passphrase
    fi
    # The published repository to start from, if there is one: a clone of it, in
    # this folder (and not in target/dist-linux, whose packages are all taken).
    if [ -n "${SGKTERM_REPO_BASE:-}" ]; then
        [ -d "$SGKTERM_REPO_BASE" ] || {
            echo "error: $SGKTERM_REPO_BASE is not a folder" >&2
            exit 2
        }
        base=$(CDPATH='' cd -- "$SGKTERM_REPO_BASE" && pwd)
        case $base in
        "$root"/target/dist-linux | "$root"/target/dist-linux/*)
            echo "error: SGKTERM_REPO_BASE must not be in target/dist-linux" >&2
            exit 2
            ;;
        "$root"/*) SGKTERM_REPO_BASE=/work/${base#"$root"/} ;;
        *)
            echo "error: SGKTERM_REPO_BASE must be inside $root" >&2
            exit 2
            ;;
        esac
        export SGKTERM_REPO_BASE
    fi
    inside --volume "$keyring:/keyring:ro" "$@" "$image" sh -c '
        # Read-only is not enough for gpg, which writes beside its keys.
        cp -R /keyring /tmp/keyring && chmod 700 /tmp/keyring
        GNUPGHOME=/tmp/keyring exec scripts/package-linux.sh --inside repo'
    ;;
check)
    [ -f "$binary" ] || {
        echo "error: $binary does not exist" >&2
        exit 2
    }
    licences
    major=${version%%.*}
    older=$version
    newer=$((major + 1)).0.0
    keys=$(mktemp -d)
    secret=$(mktemp)
    od -An -N16 -tx1 /dev/urandom | tr -d ' \n' >"$secret"
    # SGKTERM_KEEP=1 leaves the repository, to look at what went wrong.
    trap '[ -n "${SGKTERM_KEEP:-}" ] || rm -rf "$keys" "$secret" "$root/target/dist-linux/$older" "$root/target/dist-linux/$newer" "$root/target/dist-linux/repo" "$root/target/dist-linux-base"' EXIT
    chmod 700 "$keys"
    # A key for the occasion, protected as the real one should be.
    docker run --rm --user "$(id -u):$(id -g)" --env HOME=/tmp/home --volume "$keys:/keys" \
        --volume "$secret:/passphrase:ro" "$image" sh -c '
        gpg --homedir /keys --batch --pinentry-mode loopback --passphrase-file /passphrase --quick-generate-key \
            "SGKterm test <test@invalid>" rsa4096 sign never 2>/dev/null'
    fingerprint=$(docker run --rm --user "$(id -u):$(id -g)" --env HOME=/tmp/home --volume "$keys:/keys" "$image" \
        gpg --homedir /keys --batch --with-colons --list-secret-keys | sed -n 's/^fpr:::::::::\([0-9A-F]*\):$/\1/p' | head -1)
    for each in "$older" "$newer"; do
        SGKTERM_VERSION=$each SGKTERM_MAINTAINER='SGKterm test <test@invalid.test>' \
            inside --env SGKTERM_BINARY="$binary" "$image" scripts/package-linux.sh --inside build >/dev/null
    done
    # As the maintainer will sign: the command itself, the passphrase in a file.
    GNUPGHOME=$keys SGKTERM_REPO_KEY=$fingerprint SGKTERM_REPO_URL=file:///repo \
        SGKTERM_REPO_PASSPHRASE_FILE=$secret "$root/scripts/package-linux.sh" repo >/dev/null
    repo=$root/target/dist-linux/repo
    # Starting again from what was published, the rpm packages stay as they are
    # (what lets a push send only what is new); it is made again from nothing
    # by the second run, which is also checked.
    rm -rf "$root/target/dist-linux-base"
    cp -R "$repo" "$root/target/dist-linux-base"
    GNUPGHOME=$keys SGKTERM_REPO_KEY=$fingerprint SGKTERM_REPO_URL=file:///repo \
        SGKTERM_REPO_PASSPHRASE_FILE=$secret SGKTERM_REPO_BASE="$root/target/dist-linux-base" \
        "$root/scripts/package-linux.sh" repo >/dev/null
    for each in "$root"/target/dist-linux-base/rpm/*.rpm; do
        cmp -s "$each" "$repo/rpm/$(basename "$each")" || {
            echo "error: a published rpm was changed by the next publication: $(basename "$each")" >&2
            exit 1
        }
    done
    # Machines with nothing on them. A failure of one is that of the check.
    failed=0
    for machine in $("$root/scripts/linux-releases.sh" images apt); do
        echo "== $machine"
        docker run --rm --volume "$repo:/repo:ro" --env OLDER="$older" --env NEWER="$newer" "$machine" sh -eu -c '
            export DEBIAN_FRONTEND=noninteractive
            apt-get update -qq >/dev/null
            # Over the network, as users have it: apt does not check a local folder.
            apt-get install -y -qq --no-install-recommends ca-certificates python3 >/dev/null
            cp -R /repo /tmp/bad
            # A list changed after it was signed, in both forms apt reads.
            sed -i "s/Label: SGKterm/Label: SGKtermX/" /tmp/bad/apt/dists/stable/InRelease /tmp/bad/apt/dists/stable/Release
            python3 -m http.server 8080 --bind 127.0.0.1 --directory /repo >/dev/null 2>&1 &
            python3 -m http.server 8081 --bind 127.0.0.1 --directory /tmp/bad >/dev/null 2>&1 &
            sleep 2
            grep -q "apt install sgkterm" /repo/index.html
            mkdir -p /etc/apt/keyrings
            cp /repo/sgkterm.gpg /etc/apt/keyrings/sgkterm.gpg
            sed "s#URIs: .*#URIs: http://127.0.0.1:8080/apt#" /repo/sgkterm.sources >/etc/apt/sources.list.d/sgkterm.sources
            apt-get update -qq >/dev/null
            apt-get install -y -qq --no-install-recommends "sgkterm=$OLDER" >/dev/null
            [ "$(dpkg-query -W -f "\${Version}" sgkterm)" = "$OLDER" ]
            if ldd /usr/bin/sgkterm | grep "not found"; then echo "a library is missing"; exit 1; fi
            apt-get install -y -qq --no-install-recommends --only-upgrade sgkterm >/dev/null
            [ "$(dpkg-query -W -f "\${Version}" sgkterm)" = "$NEWER" ]
            sed -i "s#8080#8081#" /etc/apt/sources.list.d/sgkterm.sources
            if refused=$(apt-get update --error-on=any 2>&1); then echo "a changed list was accepted"; exit 1; fi
            printf "%s\n" "$refused" | grep -qi "signature\|not signed" || { echo "refused for another reason:"; echo "$refused"; exit 1; }
            apt-get remove -y -qq sgkterm >/dev/null
            [ ! -e /usr/bin/sgkterm ]
            echo "installed, updated, refused a changed list, removed"' || failed=1
    done
    for machine in $("$root/scripts/linux-releases.sh" images rpm); do
    echo "== $machine"
    docker run --rm --volume "$repo:/repo:ro" --env OLDER="$older" --env NEWER="$newer" "$machine" sh -eu -c '
        # Over the network, as users have it: a local folder is not checked.
        dnf -y -q install --setopt=install_weak_deps=False python3 >/dev/null
        cp -R /repo /tmp/bad
        sed -i "s/<revision>/<revision>1/" /tmp/bad/rpm/repodata/repomd.xml
        python3 -m http.server 8080 --bind 127.0.0.1 --directory /repo >/dev/null 2>&1 &
        python3 -m http.server 8081 --bind 127.0.0.1 --directory /tmp/bad >/dev/null 2>&1 &
        sleep 2
        cp /repo/sgkterm.repo /etc/yum.repos.d/sgkterm.repo
        sed -i "s#baseurl=.*#baseurl=http://127.0.0.1:8080/rpm#; s#gpgkey=.*#gpgkey=http://127.0.0.1:8080/sgkterm.asc#" /etc/yum.repos.d/sgkterm.repo
        dnf -y -q install --setopt=install_weak_deps=False "sgkterm-$OLDER" >/dev/null
        [ "$(rpm -q --qf "%{VERSION}" sgkterm)" = "$OLDER" ]
        if ldd /usr/bin/sgkterm | grep "not found"; then echo "a library is missing"; exit 1; fi
        dnf -y -q upgrade --setopt=install_weak_deps=False sgkterm >/dev/null
        [ "$(rpm -q --qf "%{VERSION}" sgkterm)" = "$NEWER" ]
        # A list that was changed after it was signed is refused.
        sed -i "s#8080/rpm#8081/rpm#" /etc/yum.repos.d/sgkterm.repo
        dnf clean all -q >/dev/null
        echo "skip_if_unavailable=False" >>/etc/yum.repos.d/sgkterm.repo
        if refused=$(dnf -y makecache 2>&1); then echo "a changed list was accepted"; exit 1; fi
        printf "%s\n" "$refused" | grep -qi "signature\|gpg" || { echo "refused for another reason:"; echo "$refused"; exit 1; }
        sed -i "s#8081/rpm#8080/rpm#" /etc/yum.repos.d/sgkterm.repo
        dnf -y -q remove sgkterm >/dev/null
        [ ! -e /usr/bin/sgkterm ]
        echo "installed, updated, refused a changed list, removed"' || failed=1
    done
    # The versions to keep come from the published repository, whose packages
    # are not downloaded again: the older version is only in the base here.
    rm -rf "$root/target/dist-linux/$older"
    [ "$(find "$root/target/dist-linux-base" -name '*.deb' -o -name '*.rpm' | grep -c "[_-]$older[_-]")" -gt 0 ] || {
        echo "error: the base holds nothing of the older version" >&2
        failed=1
    }
    keep() {
        GNUPGHOME=$keys SGKTERM_REPO_KEY=$fingerprint SGKTERM_REPO_URL=file:///repo \
            SGKTERM_REPO_PASSPHRASE_FILE=$secret SGKTERM_REPO_BASE="$root/target/dist-linux-base" \
            SGKTERM_REPO_KEEP="$1" "$root/scripts/package-linux.sh" repo >/dev/null 2>&1
    }
    if keep "$older $newer"; then
        [ "$(find "$repo" -name '*.deb' -o -name '*.rpm' | grep -c "[_-]$older[_-]")" -eq \
            "$(find "$root/target/dist-linux-base" -name '*.deb' -o -name '*.rpm' | grep -c "[_-]$older[_-]")" ] || {
            echo "error: the older version was not taken from the base" >&2
            failed=1
        }
        for each in "$root"/target/dist-linux-base/rpm/*.rpm; do
            cmp -s "$each" "$repo/rpm/$(basename "$each")" || {
                echo "error: a rpm taken from the base was changed: $(basename "$each")" >&2
                failed=1
            }
        done
    else
        echo "error: the versions to keep were not taken from the base" >&2
        failed=1
    fi
    if keep "$newer"; then
        [ "$(find "$repo" -name '*.deb' -o -name '*.rpm' | grep -c "[_-]$older[_-]")" -eq 0 ] || {
            echo "error: a version not to keep stayed" >&2
            failed=1
        }
    else
        echo "error: the newer version alone was refused" >&2
        failed=1
    fi
    if keep "$newer 9.9.9"; then
        echo "error: a version found nowhere was accepted" >&2
        failed=1
    fi
    [ "$failed" -eq 0 ] && echo "ok: the packages install, update and are removed on every family"
    exit "$failed"
    ;;
esac
