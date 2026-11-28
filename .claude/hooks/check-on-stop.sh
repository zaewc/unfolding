#!/usr/bin/env bash
# Stop hook: before the agent reports it is done, run the fast local checks that
# match the uncommitted change, so failures are fixed now instead of after a CI
# round trip. Blocks at most once per stop (stop_hook_active) to avoid loops.
set -uo pipefail

command -v jq >/dev/null || exit 0
input=$(cat)
[[ "$(jq -r '.stop_hook_active // false' <<<"$input" 2>/dev/null)" == true ]] && exit 0

root=${CLAUDE_PROJECT_DIR:-} && [[ -n "$root" ]] || exit 0
cd "$root" 2>/dev/null || exit 0
changed=$(git status --porcelain 2>/dev/null | awk '{print $NF}')
[[ -n "$changed" ]] || exit 0

out=""
if grep -qE '\.md$|^\.claude/|^scripts/' <<<"$changed"; then
  r=$(python3 scripts/check_docs.py 2>&1) || out+=$(tail -n 20 <<<"$r")$'\n'
fi
if grep -q '^\.claude/hooks/' <<<"$changed"; then
  r=$(.claude/hooks/test-guards.sh 2>&1) || out+=$(tail -n 20 <<<"$r")$'\n'
fi

if [[ -n "$out" ]]; then
  jq -n --arg r "Local checks failed for the uncommitted change. Fix before finishing:
$out" '{decision: "block", reason: $r}'
fi
exit 0
