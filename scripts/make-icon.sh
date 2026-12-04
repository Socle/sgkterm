#!/bin/sh
# Makes the macOS icon from the drawings of the logo, once they change. The icon
# is kept in the repository: assembling the application only copies it.
# Usage: scripts/make-icon.sh
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
icon=$root/crates/sgkterm-app/assets/icon
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/SGKterm.iconset"
xcrun swift "$root/scripts/make-icon.swift" "$icon/mark-dark.svg" "$icon/mark-dark-small.svg" \
    "$work/SGKterm.iconset"
iconutil --convert icns --output "$icon/SGKterm.icns" "$work/SGKterm.iconset"
echo "ok: $icon/SGKterm.icns"
