#!/usr/bin/env bash
# PreToolUse guard for Bash. Blocks commands that break a hard rule in AGENTS.md
# (or waste context) before they run. Exit 2 blocks and shows stderr to the agent.
# Fails open on its own errors: CI and branch protection remain the boundary.
set -uo pipefail

command -v jq >/dev/null || exit 0
input=$(cat)
cmd=$(jq -r '.tool_input.command // empty' <<<"$input" 2>/dev/null) || exit 0
cwd=$(jq -r '.cwd // empty' <<<"$input" 2>/dev/null) || exit 0
[[ -n "$cmd" ]] || exit 0

block() {
  printf 'Blocked by .claude/hooks/guard-bash.sh: %s\nFix: %s\n' "$1" "$2" >&2
  exit 2
}
ask() {
  jq -n --arg r "$1" '{hookSpecificOutput: {hookEventName: "PreToolUse",
    permissionDecision: "ask", permissionDecisionReason: $r}}'
  exit 0
}

ws='[[:space:]]'

# Branch of the repository the command acts on (a leading `cd`, else the session cwd).
dir=$cwd
if [[ "$cmd" =~ ^cd$ws+([^[:space:]\;\&\|]+) ]]; then
  dir=${BASH_REMATCH[1]/#\~/$HOME}
fi
common() { git -C "$1" rev-parse --path-format=absolute --git-common-dir 2>/dev/null; }
branch=""
if [[ -n "${CLAUDE_PROJECT_DIR:-}" && -n "$dir" ]] &&
  [[ "$(common "$dir")" == "$(common "$CLAUDE_PROJECT_DIR")" ]]; then
  branch=$(git -C "$dir" branch --show-current 2>/dev/null)
fi

# --- Checks and hooks are never bypassed. ---
if [[ "$cmd" =~ --no-verify|core\.hooksPath ]]; then
  block "Git hooks and checks are never bypassed." \
    "Run the command without the bypass and fix what the check reports."
fi

# --- No attribution lines in commits or PRs. ---
if [[ "$cmd" =~ git$ws+commit|gh$ws+pr$ws+(create|edit|merge) ]]; then
  shopt -s nocasematch
  if [[ "$cmd" =~ co-authored-by|generated$ws+with ]]; then
    shopt -u nocasematch
    block "Co-Authored-By and AI attribution lines are not allowed in commits or PRs." \
      "Remove those lines from the message or body and run the command again."
  fi
  shopt -u nocasematch
fi

# --- The configured Git identity is never changed. ---
if [[ "$cmd" =~ git$ws+(.*$ws)?config$ws+(--[a-z]+$ws+)*user\.(name|email)$ws+[^[:space:]-] ||
  "$cmd" =~ git$ws+-c$ws*user\.(name|email)= ||
  "$cmd" =~ GIT_(AUTHOR|COMMITTER)_(NAME|EMAIL)= ||
  "$cmd" =~ git$ws+commit.*--author ]]; then
  block "The configured Git identity is used as is." "Drop the identity override."
fi

# --- main only moves through PRs. ---
if [[ "$cmd" =~ git$ws+commit && "$branch" == main ]]; then
  block "Commits are not made on main; every change goes through a PR." \
    "git checkout -b <type>/<short-slug>, then commit there."
fi
if [[ "$cmd" =~ git$ws+push ]]; then
  if [[ "$cmd" =~ ($ws)(-f|--force|--force-with-lease|--all|--mirror)($ws|=|$) ]]; then
    block "Force pushes and pushing every branch are not allowed." \
      "Push only your branch: git push -u origin <type>/<short-slug>."
  fi
  if [[ "$cmd" =~ git$ws+push$ws+[^[:space:]]+$ws+(\+?[^[:space:]]*:)?(refs/heads/)?main($ws|$) ]] ||
    [[ "$cmd" =~ git$ws+push($ws+-[^[:space:]]+)*$ws*($|[\;\&\|]) && "$branch" == main ]]; then
    block "main is never pushed to directly." \
      "Push your branch and open a PR: git push -u origin <branch>; gh pr create."
  fi
fi

# --- Merges only after green CI; protection is changed only by the owner. ---
if [[ "$cmd" =~ gh$ws+pr$ws+merge && "$cmd" =~ --admin ]]; then
  block "--admin merges past failing or pending checks." \
    "gh pr checks <n> --watch, fix failures, then gh pr merge <n> --squash --delete-branch."
fi
if [[ "$cmd" =~ gh$ws+api && "$cmd" =~ /protection ]] && [[ "$cmd" =~ -X$ws*(PUT|DELETE|PATCH|POST)|--method$ws+(PUT|DELETE|PATCH|POST) ]]; then
  ask "This changes branch protection. Only the owner changes it. Allow only if you asked for this."
fi

# --- Destructive commands on broad paths. ---
if [[ "$cmd" =~ rm$ws+-[a-zA-Z]*[rR][a-zA-Z]*$ws+(/|~|\$HOME|\.\.?)/?($ws|$) ]]; then
  block "Recursive removal of /, ~, \$HOME, . or .. is never run by an agent." \
    "Remove the specific path you created."
fi

# --- Context budget: no full log or lockfile dumps. ---
if [[ "$cmd" =~ gh$ws+run$ws+view.*--log($ws|$) && ! "$cmd" =~ \| ]]; then
  block "Full CI logs flood the context." \
    "gh run view <id> --log-failed | tail -n 80"
fi
if [[ "$cmd" =~ (^|[\;\&\|]$ws*)(cat|less|more)$ws+[^\|]*(pnpm-lock\.yaml|package-lock\.json|yarn\.lock|Cargo\.lock)($ws*$|$ws*[\;\&]) ]]; then
  block "Lockfiles are thousands of lines." \
    "Search instead: grep -n '<package>' <lockfile> | head"
fi

exit 0
