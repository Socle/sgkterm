#!/bin/sh
# Writes in Markdown which packages a Cargo.lock brings in another version than
# the one before. Renovate cannot say it for its lock file maintenance.
# Usage: scripts/lock-changes.sh <former Cargo.lock> <new Cargo.lock>
set -eu

if [ $# -ne 2 ]; then
    echo "usage: $0 <former Cargo.lock> <new Cargo.lock>" >&2
    exit 2
fi

# One line a package: its name, then every version of it, joined.
versions() {
    awk -F'"' '/^name = /{name=$2} /^version = / && name {print name, $2; name=""}' "$1" |
        LC_ALL=C sort -u |
        awk '{all[$1] = all[$1] == "" ? $2 : all[$1] ", " $2}
             END {for (name in all) print name "\t" all[name]}' |
        LC_ALL=C sort
}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
versions "$1" >"$work/former"
versions "$2" >"$work/new"

awk -F'\t' '
    FNR == NR {former[$1] = $2; next}
    {
        seen[$1] = 1
        if (!($1 in former)) print $1 "\t—\t" $2
        else if (former[$1] != $2) print $1 "\t" former[$1] "\t" $2
    }
    END {for (name in former) if (!(name in seen)) print name "\t" former[name] "\t—"}
' "$work/former" "$work/new" | LC_ALL=C sort >"$work/changes"

echo "### Package versions"
echo
if [ -s "$work/changes" ]; then
    echo "| Package | Before | After |"
    echo "|---|---|---|"
    awk -F'\t' '{print "| `" $1 "` | " $2 " | " $3 " |"}' "$work/changes"
else
    echo "No package version changes: only how versions are shared between dependencies moved."
fi
