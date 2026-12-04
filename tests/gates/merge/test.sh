#!/bin/sh
# Proves that scripts/merge.sh only merges a pull request whose checks are green.
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/../../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

export FAKE_PR="$work/pr.json"
export FAKE_MERGES="$work/merges"
PATH="$root/tests/gates/merge/bin:$PATH"

# check <name> <status> <conclusion> <start time>
check() {
    printf '{"__typename":"CheckRun","name":"%s","status":"%s","conclusion":"%s","startedAt":"%s"}' "$@"
}
ok() { check "$1" COMPLETED SUCCESS "${2:-2026-01-01T10:00:00Z}"; }

# pull_request <state> <draft> [check...]
pull_request() {
    state=$1
    draft=$2
    shift 2
    checks=$(IFS=,; echo "$*")
    printf '{"state":"%s","isDraft":%s,"headRefOid":"abc123","statusCheckRollup":[%s]}' \
        "$state" "$draft" "$checks" >"$FAKE_PR"
    : >"$FAKE_MERGES"
}

fail() {
    echo "error: $1" >&2
    shift
    printf '%s\n' "$@" >&2
    exit 1
}

# refused <description> <text expected in the output>
refused() {
    if output=$("$root/scripts/merge.sh" 7 2>&1); then
        fail "merged: $1" "$output"
    fi
    [ ! -s "$FAKE_MERGES" ] || fail "gh pr merge was called: $1"
    printf '%s\n' "$output" | grep -q -- "$2" || fail "refused for another reason: $1" "$output"
    echo "ok: refuses $1"
}

# merged <description>
merged() {
    output=$("$root/scripts/merge.sh" 7 2>&1) || fail "refused: $1" "$output"
    [ "$(cat "$FAKE_MERGES")" = "7 --squash --match-head-commit abc123" ] ||
        fail "unexpected merge call: $1" "$(cat "$FAKE_MERGES")"
    echo "ok: merges $1"
}

pull_request OPEN false "$(ok Linux)" "$(ok macOS)"
merged "when Linux and macOS succeeded"

pull_request OPEN false "$(ok Linux)" \
    "$(check macOS COMPLETED SKIPPED 2026-01-01T09:00:00Z)" "$(ok macOS)"
merged "when an older run skipped macOS"

pull_request OPEN false "$(ok Linux)" \
    "$(check macOS COMPLETED CANCELLED 2026-01-01T09:00:00Z)" "$(ok macOS)"
merged "when an older run was cancelled"

pull_request OPEN true "$(ok Linux)" "$(ok macOS)"
refused "a draft" "is a draft"

pull_request MERGED false "$(ok Linux)" "$(ok macOS)"
refused "a pull request that is not open" "not open"

pull_request OPEN false
refused "a pull request without checks" "Linux has not succeeded"

pull_request OPEN false "$(ok Linux)" "$(check macOS COMPLETED SKIPPED 2026-01-01T10:00:00Z)"
refused "a skipped macOS check" "macOS has not succeeded"

pull_request OPEN false "$(check Linux COMPLETED FAILURE 2026-01-01T10:00:00Z)" "$(ok macOS)"
refused "a failed check" "Linux: FAILURE"

pull_request OPEN false "$(ok Linux)" "$(ok macOS)" \
    "$(check macOS COMPLETED FAILURE 2026-01-01T11:00:00Z)"
refused "a failure newer than a success" "macOS: FAILURE"

pull_request OPEN false "$(ok Linux)" "$(ok macOS)" \
    "$(check macOS QUEUED "" 0001-01-01T00:00:00Z)"
refused "a queued run beside an older success" "macOS: QUEUED"

pull_request OPEN false "$(ok Linux)" "$(ok macOS)" \
    '{"__typename":"StatusContext","context":"other","state":"PENDING","startedAt":"2026-01-01T10:00:00Z"}'
refused "a pending commit status" "other: PENDING"
