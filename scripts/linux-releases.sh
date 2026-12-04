#!/bin/sh
# What follows from the supported Linux releases (packaging/linux/releases.txt,
# or the file LINUX_RELEASES names).
# Usage: scripts/linux-releases.sh images apt|rpm
#          The container images of a package family.
#        scripts/linux-releases.sh watch <folder> <today>
#          What to add or remove, from <folder>/<product>.json as
#          https://endoflife.date/api/<product>.json gives them.
#        scripts/linux-releases.sh check-docs <README>
#          Fails unless the table of the README names the same releases.
#        scripts/linux-releases.sh keep
#          Of the version tags read, those the package repository keeps: the
#          latest patch of each of the ten newest minor versions.
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
list=${LINUX_RELEASES:-$root/packaging/linux/releases.txt}

entries() {
    grep -Ev '^[[:space:]]*(#|$)' "$list"
}

case ${1:-} in
images)
    case ${2:?images needs apt or rpm} in
    apt) entries | awk '$2 != "fedora" { print $1 }' ;;
    rpm) entries | awk '$2 == "fedora" { print $1 }' ;;
    *) echo "error: $2 is neither apt nor rpm" >&2 && exit 2 ;;
    esac
    ;;
watch)
    folder=${2:?watch needs a folder}
    today=${3:?watch needs the date}
    for product in $(entries | awk '{ print $2 }' | uniq); do
        listed=$(entries | awk -v p="$product" '$2 == p { print $3 }' | jq -R . | jq -sc .)
        # Newer than the oldest listed, already out, still supported.
        jq -r --arg product "$product" --arg today "$today" --argjson listed "$listed" '
            def number: split(".") | map(tonumber);
            def ended: (.eol | type) == "string" and .eol <= $today;
            ($listed | map(number) | min) as $oldest
            | sort_by(.cycle | number)[]
            | . as $one
            | if ($listed | index($one.cycle)) then
                  select(ended) | "ended: \($product) \(.cycle)"
              else
                  select((.cycle | number) > $oldest and .releaseDate <= $today and (ended | not))
                  | "new: \($product) \(.cycle)"
              end' "$folder/$product.json"
    done
    ;;
check-docs)
    readme=${2:?check-docs needs a file}
    said=$(grep -E '^\| (Debian|Ubuntu|Fedora) \| [0-9.]+ \|' "$readme" |
        awk -F'|' '{ gsub(/ /, ""); print tolower($2), $3 }' | sort)
    wanted=$(entries | awk '{ print $2, $3 }' | sort)
    if [ "$said" != "$wanted" ]; then
        echo "error: $readme does not name the releases of $list" >&2
        exit 1
    fi
    echo "ok: $readme names the supported releases"
    ;;
keep)
    grep -Ex 'v[0-9]+\.[0-9]+\.[0-9]+' |
        sed 's/^v//' |
        sort -t. -k1,1nr -k2,2nr -k3,3nr |
        awk -F. '!seen[$1 "." $2]++ { print "v" $0 }' |
        head -10
    ;;
*)
    echo "usage: $0 images apt|rpm | watch <folder> <today> | check-docs <README> | keep" >&2
    exit 2
    ;;
esac
