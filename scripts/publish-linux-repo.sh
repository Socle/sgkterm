#!/bin/sh
# Puts the package repositories made by scripts/package-linux.sh on GitHub, as the
# only commit of the branch main of the repository that GitHub Pages serves, and
# sends only the files the repository does not already hold.
#
# Usage: scripts/publish-linux-repo.sh [--dry-run] OWNER/REPO FOLDER
#
#   FOLDER is target/dist-linux/repo. The files GitHub already has, by content, are
#   named in the new tree and not sent again; the others are sent one by one; then
#   a commit without parent is made and main is moved to it, so that no history is
#   kept: what the commit does not contain is gone from the site. Afterwards the
#   branch is read back and must hold exactly the files of FOLDER.
#   --dry-run reads and says what would be sent, and sends nothing.
#
# SGKTERM_PUBLISH_NAME and SGKTERM_PUBLISH_EMAIL name the author of the commit
# (use an address that may be public). The repository must already have a main
# branch (the first publication is made with git). Its name must end with
# -packages: this must never be the repository of the code.
# Needs gh, logged in with access to the repository, jq and git.
set -eu

dry_run=
if [ "${1:-}" = --dry-run ]; then
    dry_run=1
    shift
fi
[ $# -eq 2 ] || {
    echo "usage: $0 [--dry-run] OWNER/REPO FOLDER" >&2
    exit 2
}
repo=$1
folder=$2
case $repo in
*/*-packages) ;;
*)
    echo "error: $repo is not a repository of packages (its name must end with -packages)" >&2
    exit 2
    ;;
esac
[ -d "$folder" ] || {
    echo "error: $folder is not a folder" >&2
    exit 2
}
if [ -z "$dry_run" ]; then
    : "${SGKTERM_PUBLISH_NAME:?SGKTERM_PUBLISH_NAME names the author of the commit}"
    : "${SGKTERM_PUBLISH_EMAIL:?SGKTERM_PUBLISH_EMAIL gives the address of the author}"
fi
for tool in gh jq git; do
    command -v "$tool" >/dev/null || {
        echo "error: $tool is needed" >&2
        exit 2
    }
done

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
api() { gh api "$@"; }

# What the folder holds: "<git digest> <path>", sorted by path.
(
    cd "$folder"
    find . -type f ! -path './.git/*' | sed 's|^\./||' | LC_ALL=C sort | while IFS= read -r file; do
        printf '%s %s\n' "$(git hash-object --no-filters -- "$file")" "$file"
    done
) >"$work/local"
LC_ALL=C sort -o "$work/local" "$work/local"
[ -s "$work/local" ] || {
    echo "error: $folder holds no file" >&2
    exit 1
}

# What the repository holds now.
tip=$(api "repos/$repo/git/ref/heads/main" | jq -r .object.sha)
tree=$(api "repos/$repo/git/commits/$tip" | jq -r .tree.sha)
api "repos/$repo/git/trees/$tree?recursive=1" >"$work/remote.json"
[ "$(jq -r .truncated "$work/remote.json")" = false ] || {
    echo "error: GitHub gives only a part of the tree of $repo" >&2
    exit 1
}
jq -r '.tree[] | select(.type == "blob") | .sha' "$work/remote.json" | LC_ALL=C sort -u >"$work/have"

# What has to be sent: the contents it does not have, once each.
LC_ALL=C sort -u "$work/local" | while IFS=' ' read -r sha file; do
    grep -qx "$sha" "$work/have" || printf '%s %s\n' "$sha" "$file"
done | LC_ALL=C sort -u -k1,1 >"$work/send"
bytes=0
while IFS=' ' read -r _ file; do
    bytes=$((bytes + $(wc -c <"$folder/$file")))
done <"$work/send"
printf '%s files in the repository, %s to send (%s bytes), the others are already on GitHub\n' \
    "$(wc -l <"$work/local" | tr -d ' ')" "$(wc -l <"$work/send" | tr -d ' ')" "$bytes"
[ -z "$dry_run" ] || {
    sed 's/^[0-9a-f]* /  would send: /' "$work/send"
    exit 0
}

# Send them.
while IFS=' ' read -r sha file; do
    base64 <"$folder/$file" | tr -d '\n' >"$work/b64"
    jq -n --rawfile content "$work/b64" '{content: $content, encoding: "base64"}' >"$work/blob.json"
    sent=$(api "repos/$repo/git/blobs" --input "$work/blob.json" | jq -r .sha)
    [ "$sent" = "$sha" ] || {
        echo "error: GitHub gave $sent for $file, expected $sha" >&2
        exit 1
    }
    echo "sent $file"
done <"$work/send"

# The tree of the folder, and a commit without parent.
jq -R -s '{tree: (split("\n") | map(select(length > 0) | capture("^(?<sha>[0-9a-f]+) (?<path>.*)$")
    | {path, mode: "100644", type: "blob", sha}))}' "$work/local" >"$work/tree.json"
new_tree=$(api "repos/$repo/git/trees" --input "$work/tree.json" | jq -r .sha)
jq -n --arg tree "$new_tree" --arg name "$SGKTERM_PUBLISH_NAME" --arg email "$SGKTERM_PUBLISH_EMAIL" \
    '{message: "Packages", tree: $tree, parents: [], author: {name: $name, email: $email}, committer: {name: $name, email: $email}}' \
    >"$work/commit.json"
commit=$(api "repos/$repo/git/commits" --input "$work/commit.json" | jq -r .sha)

# Move main, unless someone else moved it since it was read.
[ "$(api "repos/$repo/git/ref/heads/main" | jq -r .object.sha)" = "$tip" ] || {
    echo "error: main of $repo changed while this ran; nothing was moved" >&2
    exit 1
}
jq -n --arg sha "$commit" '{sha: $sha, force: true}' >"$work/ref.json"
api -X PATCH "repos/$repo/git/refs/heads/main" --input "$work/ref.json" >/dev/null

# Read it back.
now=$(api "repos/$repo/git/ref/heads/main" | jq -r .object.sha)
[ "$now" = "$commit" ] || {
    echo "error: main of $repo is $now, not $commit" >&2
    exit 1
}
api "repos/$repo/git/trees/$new_tree?recursive=1" |
    jq -r '.tree[] | select(.type == "blob") | "\(.sha) \(.path)"' | LC_ALL=C sort >"$work/after"
cmp -s "$work/after" "$work/local" || {
    echo "error: what main of $repo holds is not what $folder holds" >&2
    diff "$work/local" "$work/after" >&2 || true
    exit 1
}
echo "main of $repo is now $commit, one commit, holding the $(wc -l <"$work/local" | tr -d ' ') files of $folder"
