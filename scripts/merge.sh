#!/bin/sh
# Merges a pull request only when its checks are green, and only the commit that
# was checked.
# Usage: scripts/merge.sh <pull request number>
set -eu

if [ $# -ne 1 ]; then
    echo "usage: $0 <pull request number>" >&2
    exit 2
fi
number=$1

pull_request=$(gh pr view "$number" --json state,isDraft,headRefOid,statusCheckRollup)

problems=$(printf '%s' "$pull_request" | jq -r '
    def final: IN("SUCCESS", "FAILURE", "ERROR", "CANCELLED", "SKIPPED", "NEUTRAL",
                  "TIMED_OUT", "ACTION_REQUIRED", "STARTUP_FAILURE", "STALE");
    [ .statusCheckRollup[]
      | if .__typename == "StatusContext"
        then {name: .context, at: .startedAt, result: .state}
        else {name, at: .startedAt,
              result: (if .status == "COMPLETED" then .conclusion else .status end)}
        end ] as $runs
    # A run that has not finished blocks, whatever its age.
    | [ $runs[] | select(.result | final | not) ] as $unfinished
    # Otherwise the latest run of each check decides.
    | ($runs | group_by(.name) | map(max_by(.at))) as $latest
    | [ (select(.state != "OPEN") | "the pull request is not open"),
        (select(.isDraft) | "the pull request is a draft"),
        (("Linux", "macOS") as $name
          | select(all($latest[]; .name != $name or .result != "SUCCESS"))
          | "\($name) has not succeeded"),
        ($unfinished[] | "\(.name): \(.result)"),
        ($latest[] | select(.result | IN("SUCCESS", "SKIPPED", "NEUTRAL") | not)
          | "\(.name): \(.result)")
      ] | unique[]')

if [ -n "$problems" ]; then
    echo "error: pull request $number cannot be merged:" >&2
    printf '%s\n' "$problems" >&2
    exit 1
fi

# Refuses the merge if a commit arrived after the checks were read.
head=$(printf '%s' "$pull_request" | jq -r .headRefOid)
gh pr merge "$number" --squash --match-head-commit "$head"
