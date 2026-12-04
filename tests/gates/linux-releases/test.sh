#!/bin/sh
# Proves that scripts/linux-releases.sh tells which releases to follow, which
# versions the package repository keeps, and when the README says otherwise than
# the list.
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/../../.." && pwd)
here=$root/tests/gates/linux-releases
script=$root/scripts/linux-releases.sh
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# expect <description> <expected text> <actual text>
expect() {
    if [ "$2" != "$3" ]; then
        echo "error: $1: expected:" >&2
        printf '%s\n' "$2" >&2
        echo "got:" >&2
        printf '%s\n' "$3" >&2
        exit 1
    fi
    echo "ok: $1"
}

cat >"$work/list" <<LIST
# image product release
debian:trixie-slim debian 13
ubuntu:26.04 ubuntu 26.04
fedora:45 fedora 45
LIST
export LINUX_RELEASES="$work/list"

expect "the images of apt" "debian:trixie-slim
ubuntu:26.04" "$("$script" images apt)"
expect "the images of rpm" "fedora:45" "$("$script" images rpm)"

# Newer releases already out, and listed ones no longer supported. Neither an
# older release nor one to come is told.
expect "nothing to follow" "" "$("$script" watch "$here/releases" 2026-12-04)"
expect "a new release and an ended one" "new: ubuntu 27.04
ended: fedora 45" "$("$script" watch "$here/releases" 2027-12-09)"

expect "the latest patch of the ten newest minor versions" \
    "v1.1.0 v1.0.2 v0.10.0 v0.9.1 v0.8.0 v0.7.0 v0.6.0 v0.5.0 v0.4.0 v0.3.0" \
    "$(printf '%s\n' v0.1.0 v0.2.0 v0.3.0 v0.4.0 v0.5.0 v0.6.0 v0.7.0 v0.8.0 \
        v0.9.0 v0.9.1 v0.10.0 v1.0.0 v1.0.2 v1.0.1 v1.1.0 nightly |
        "$script" keep | tr '\n' ' ' | sed 's/ $//')"

printf '| Debian | 13 |\n| Ubuntu | 26.04 |\n| Fedora | 45 |\n' >"$work/README.md"
"$script" check-docs "$work/README.md" >/dev/null
echo "ok: a README that agrees"
printf '| Debian | 13 |\n| Fedora | 45 |\n' >"$work/README.md"
if "$script" check-docs "$work/README.md" >/dev/null 2>&1; then
    echo "error: a missing release was accepted" >&2
    exit 1
fi
printf '| Debian | 13 |\n| Ubuntu | 26.04 |\n| Fedora | 45 |\n| Fedora | 44 |\n' >"$work/README.md"
if "$script" check-docs "$work/README.md" >/dev/null 2>&1; then
    echo "error: a release of the README alone was accepted" >&2
    exit 1
fi
echo "ok: a README that disagrees is refused"

# The page at the root of the package repository.
page=$("$script" page https://packages.sgkterm.test 0123456789ABCDEF0123456789ABCDEF01234567)
for wanted in \
    'https://packages.sgkterm.test/sgkterm.sources' \
    'https://packages.sgkterm.test/sgkterm.repo' \
    '0123 4567 89AB CDEF 0123 4567 89AB CDEF 0123 4567' \
    '<li>Debian 13</li>' '<li>Ubuntu 26.04</li>' '<li>Fedora 45</li>'; do
    case $page in
    *"$wanted"*) ;;
    *) echo "error: the page does not say $wanted" >&2 && exit 1 ;;
    esac
done
echo "ok: the page says how to install, from where, and on what"

# The list and the README of the project.
unset LINUX_RELEASES
"$script" check-docs "$root/README.md"
