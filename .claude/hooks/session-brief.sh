#!/usr/bin/env bash
# SessionStart hook: prints a few lines of state so the agent does not spend
# tool calls rediscovering it. Plain stdout is added to the session context.
# Network calls are bounded and optional; any failure just drops that line.
set -uo pipefail

root=${CLAUDE_PROJECT_DIR:-$(git rev-parse --show-toplevel 2>/dev/null)} || exit 0
cd "$root" 2>/dev/null || exit 0

branch=$(git branch --show-current 2>/dev/null)
dirty=$(git status --porcelain 2>/dev/null | wc -l | tr -d ' ')
echo "unfolding: branch=${branch:-detached} uncommitted=${dirty}. Map: AGENTS.md, docs/README.md."

command -v gh >/dev/null || exit 0
t() { if command -v timeout >/dev/null; then timeout 6 "$@"; else "$@"; fi; }

prs=$(t gh pr list --state open --limit 5 --json number,title,headRefName \
  --jq '.[] | "#\(.number) \(.title) [\(.headRefName)]"' 2>/dev/null)
[[ -n "$prs" ]] && printf 'Open PRs:\n%s\n' "$prs"

ms=$(t gh api 'repos/{owner}/{repo}/milestones?state=open&sort=title&direction=asc&per_page=1' \
  --jq '.[0].title // empty' 2>/dev/null)
if [[ -n "$ms" ]]; then
  next=$(t gh issue list --state open --milestone "$ms" --label P0 --limit 3 \
    --search 'sort:created-asc -label:type:decision -label:type:research' \
    --json number,title --jq '.[] | "#\(.number) \(.title)"' 2>/dev/null)
  [[ -n "$next" ]] && printf 'Next P0 in %s (oldest first):\n%s\n' "$ms" "$next"
fi
decisions=$(t gh issue list --state open --label type:decision --limit 50 \
  --json number --jq 'length' 2>/dev/null)
[[ "${decisions:-0}" != 0 ]] && echo "Open owner decisions: $decisions (gh issue list --label type:decision)"
exit 0
