#!/bin/sh
# What scripts/lock-changes.sh says of two small lock files.
set -eu

cd "$(dirname -- "$0")/.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

package() {
    printf '[[package]]\nname = "%s"\nversion = "%s"\n\n' "$1" "$2"
}
{ package kept 1.0.0; package moved 1.0.0; package gone 0.1.0; package two 1.0.0; package two 2.0.0; } >"$work/former"
{ package kept 1.0.0; package moved 1.1.0; package new 0.2.0; package two 2.0.0; package two 1.0.0; } >"$work/new"

cat >"$work/expected" <<'END'
### Package versions

| Package | Before | After |
|---|---|---|
| `gone` | 0.1.0 | — |
| `moved` | 1.0.0 | 1.1.0 |
| `new` | — | 0.2.0 |
END
scripts/lock-changes.sh "$work/former" "$work/new" | diff "$work/expected" -
scripts/lock-changes.sh "$work/former" "$work/former" | grep -q '^No package version changes'
echo "ok: the changes of a lock file are listed"
