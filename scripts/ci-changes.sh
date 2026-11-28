#!/usr/bin/env bash
# Whether a pull request changes anything besides documentation and agent
# guidance, so app CI can skip building and testing it. Prints `code=true` or
# `code=false` and appends it to $GITHUB_OUTPUT when set.
#
# Workflows skip their expensive steps, never the job: a job filtered out by
# `paths` never reports its required check and the PR would wait forever.
# Anything unrecognized, an empty diff, or any event but a pull request counts
# as code: when in doubt, run everything.
#
# On a pull request, actions/checkout checks out the merge commit, whose first
# parent is the base branch, so HEAD^1..HEAD is what the PR changes. The
# checkout needs fetch-depth: 2.
set -euo pipefail

code=true
if [ "${EVENT:-}" = pull_request ]; then
  changed=$(git diff --name-only HEAD^1 HEAD)
  if [ -n "$changed" ]; then
    code=false
    while IFS= read -r path; do
      case "$path" in
        docs/* | .claude/* | .coderabbit.yaml | *.md) ;;
        *) code=true ;;
      esac
    done <<<"$changed"
  fi
fi

echo "code=$code"
if [ -n "${GITHUB_OUTPUT:-}" ]; then
  echo "code=$code" >>"$GITHUB_OUTPUT"
fi
