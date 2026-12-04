#!/bin/sh
# Fails when the core depends, directly or not, on a user interface library.
# Usage: scripts/check-core-deps.sh [manifest] [package]
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
manifest=${1:-$root/Cargo.toml}
package=${2:-sgkterm-core}

# A name also covers its companion crates, such as gpui_macros or wgpu-core.
forbidden='^(gpui|iced|tauri|egui|eframe|winit|wgpu|slint|dioxus|gtk|gtk4|cocoa|objc2-app-kit|objc2-ui-kit)([-_][A-Za-z0-9_-]*)? '

tree=$(cargo tree --locked --manifest-path "$manifest" --package "$package" \
    --all-features --target all --prefix none --format '{p}')
found=$(printf '%s\n' "$tree" | grep -E "$forbidden" | sort -u || true)

if [ -n "$found" ]; then
    echo "error: $package depends on user interface libraries:" >&2
    printf '%s\n' "$found" >&2
    exit 1
fi
