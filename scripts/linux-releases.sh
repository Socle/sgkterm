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
#        scripts/linux-releases.sh page <address> <fingerprint>
#          The page at the root of the package repository.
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
page)
    base=${2:?page needs the address of the repository}
    key=$(printf '%s' "${3:?page needs the fingerprint of the key}" | sed 's/..../& /g; s/ $//')
    supported=$(entries | awk '{ print "<li>" toupper(substr($2, 1, 1)) substr($2, 2) " " $3 "</li>" }')
    cat <<PAGE
<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>SGKterm packages</title>
<style>
:root { color-scheme: light dark; }
body { font: 16px/1.6 system-ui, sans-serif; max-width: 46rem; margin: 3rem auto; padding: 0 1rem; }
pre { overflow-x: auto; padding: 1rem; border: 1px solid #8886; border-radius: 6px; }
</style>
</head>
<body>
<h1>SGKterm packages</h1>
<p>Linux packages of <a href="https://github.com/Socle/sgkterm">SGKterm</a>, a desktop SSH client.</p>
<h2>Debian and Ubuntu</h2>
<pre>sudo mkdir -p /etc/apt/keyrings
sudo curl -fsSLo /etc/apt/keyrings/sgkterm.gpg $base/sgkterm.gpg
sudo curl -fsSLo /etc/apt/sources.list.d/sgkterm.sources $base/sgkterm.sources
sudo apt update &amp;&amp; sudo apt install sgkterm</pre>
<h2>Fedora</h2>
<pre>sudo curl -fsSLo /etc/yum.repos.d/sgkterm.repo $base/sgkterm.repo
sudo dnf install sgkterm</pre>
<h2>Supported releases</h2>
<p>64-bit Intel, AMD and Arm processors.</p>
<ul>
$supported
</ul>
<p>On anything else, <a href="https://github.com/Socle/sgkterm/blob/main/docs/development/building.md">build SGKterm from its sources</a>.</p>
<h2>Signing key</h2>
<p><a href="$base/sgkterm.asc">sgkterm.asc</a>, fingerprint <code>$key</code>.
Compare it with the one of the <a href="https://github.com/Socle/sgkterm#install">project</a>.</p>
</body>
</html>
PAGE
    ;;
*)
    echo "usage: $0 images apt|rpm | watch <folder> <today> | check-docs <README> | keep | page <address> <fingerprint>" >&2
    exit 2
    ;;
esac
