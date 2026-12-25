#!/bin/bash
# Succeeds once the smoke test, CI and CI Windows all passed for a commit pushed to the repository,
# waiting for the ones still running: release.yml publishes nothing before. They are not run again
# there. A workflow whose pull request run already tested this commit's own tree is passed at once
# (tools/release/pr-proof.mjs); without that proof, its run for the push is waited for.
# The smoke test (build-windows.yml: the installer, installed and driven) has no run on main: the
# release pull request runs it, and its proof is the only way. It is asked first, so that a
# release without it stops at once.
# Usage: GH_TOKEN=… GITHUB_REPOSITORY=owner/name tools/release/wait-for-ci.sh <commit>
# WAIT_START (s): how long a run may take to appear after the push. WAIT_END: how long it may last.
set -euo pipefail

here="$(dirname "$0")"

commit="${1:?usage: wait-for-ci.sh <commit>}"
repository="${GITHUB_REPOSITORY:?}"
wait_start="${WAIT_START:-180}"
wait_end="${WAIT_END:-3000}"

# The state of the latest run of workflow $1 for the commit: `none`, `running`, or its conclusion.
# Only pushes count here: a pull request's run tests a merge with main that may not be this
# commit, which pr-proof.mjs settles first.
state() {
  gh api "repos/$repository/actions/workflows/$1/runs?head_sha=$commit&event=push&per_page=1" \
    --jq '.workflow_runs[0] // {} | if .id == null then "none" elif .status != "completed" then "running" else .conclusion end'
}

smoke=build-windows.yml
# (its exit code alone decides, as below)
if proved="$(node "$here/pr-proof.mjs" "$smoke" "$commit")"; then
  printf '%s: %s\n' "$smoke" "$proved"
else
  printf '%s: %s\n' "$smoke" "$proved"
  printf '%s did not pass on the tree of %s: nothing is published; run the smoke test on the release pull request (a branch chore/release-v*, up to date with main), merge it once it passed, then tag the merge commit.\n' "$smoke" "$commit" >&2
  exit 1
fi

for workflow in ci.yml ci-windows.yml; do
  # (its exit code alone decides: 0 only for a run with the same tree)
  if proved="$(node "$here/pr-proof.mjs" "$workflow" "$commit")"; then
    printf '%s: %s\n' "$workflow" "$proved"
    continue
  fi
  printf '%s: %s\n' "$workflow" "$proved"
  said=""
  while :; do
    # (GitHub may not answer once: asked again, within the same limits)
    now="$(state "$workflow")" || now="unknown"
    [ "$now" = "$said" ] || printf '%s: %s\n' "$workflow" "$now"
    said="$now"
    case "$now" in
      success) break ;;
      none) limit="$wait_start" ;;
      running | unknown) limit="$wait_end" ;;
      *)
        printf '%s ended with "%s" for %s: nothing is published. Run it again, then this job.\n' "$workflow" "$now" "$commit" >&2
        exit 1
        ;;
    esac
    if [ "$SECONDS" -ge "$limit" ]; then
      printf '%s: still "%s" for %s after %s s. The tag goes on the merge commit of the release pull request, on main.\n' "$workflow" "$now" "$commit" "$SECONDS" >&2
      exit 1
    fi
    sleep 15
  done
done
