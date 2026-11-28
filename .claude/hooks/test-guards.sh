#!/usr/bin/env bash
# Tests for the PreToolUse guards. Run: .claude/hooks/test-guards.sh (needs jq).
# Feeds each hook the JSON Claude Code would send and checks the outcome:
# allow (exit 0, no decision), block (exit 2) or ask (JSON on stdout).
set -uo pipefail

hooks=$(cd "$(dirname "$0")" && pwd)
root=$(git -C "$hooks" rev-parse --show-toplevel)
export CLAUDE_PROJECT_DIR=$root
failures=0
cases=0

run() { # hook expected json
  local out code got
  out=$("$hooks/$1" <<<"$3" 2>/dev/null)
  code=$?
  case $code in
    2) got=block ;;
    0) case $out in *'"ask"'*) got=ask ;; *) got=allow ;; esac ;;
    *) got="exit $code" ;;
  esac
  cases=$((cases + 1))
  if [[ "$got" != "$2" ]]; then
    printf 'FAIL %s: expected %s, got %s for %s\n' "$1" "$2" "$got" "$3"
    failures=$((failures + 1))
  fi
}
bash_case() { # expected command [cwd]
  run guard-bash.sh "$1" "$(jq -n --arg c "$2" --arg d "${3:-/tmp}" \
    '{tool_name: "Bash", cwd: $d, tool_input: {command: $c}}')"
}
edit_case() { # expected relative-path new-text
  run guard-edit.sh "$1" "$(jq -n --arg f "$root/$2" --arg s "$3" \
    '{tool_name: "Edit", tool_input: {file_path: $f, old_string: "x", new_string: $s}}')"
}

# Allowed everyday commands.
bash_case allow 'git status -s'
bash_case allow 'git push -u origin docs/prd'
bash_case allow 'gh pr merge 12 --squash --delete-branch'
bash_case allow 'gh run view 1 --log-failed | tail -n 80'
bash_case allow "grep -n serde Cargo.lock | head"
bash_case allow 'git commit -m "docs(product): add prd"'

# Bypasses and attribution.
bash_case block 'git commit --no-verify -m "x"'
bash_case block 'git -c core.hooksPath=/dev/null commit -m x'
bash_case block $'git commit -m "x\n\nCo-Authored-By: Claude <noreply@anthropic.com>"'
bash_case block 'gh pr create --title t --body "Generated with [Claude Code]"'

# Identity.
bash_case block 'git config user.email someone@example.com'
bash_case block 'GIT_AUTHOR_NAME=bot git commit -m x'
bash_case allow 'git config user.email'

# Pushes and merges.
bash_case block 'git push origin main'
bash_case block 'git push --force origin docs/x'
bash_case block 'git push -f'
bash_case block 'git push --all'
bash_case block 'gh pr merge 3 --admin --squash'
bash_case ask 'gh api -X PUT repos/o/r/branches/main/protection --input p.json'
bash_case allow 'gh api repos/o/r/branches/main/protection'

# Destructive and context-wasting commands.
bash_case block 'rm -rf ~'
bash_case block 'rm -rf .'
bash_case allow 'rm -rf ./tmp-build'
bash_case block 'gh run view 123 --log'
bash_case block 'cat pnpm-lock.yaml'

# Edits.
edit_case block '.env' 'TOKEN=1'
edit_case allow '.env.example' 'TOKEN='
edit_case block 'keys/app.pem' 'x'
edit_case block 'Cargo.lock' 'x'
edit_case block 'docs/x.md' 'Co-Authored-By: Claude <x>'
edit_case allow 'docs/x.md' 'plain text'
edit_case allow '.claude/hooks/test-guards.sh' 'Co-Authored-By: Claude <x>'

# Commit on main is blocked only when the repository is on main.
if [[ "$(git -C "$root" branch --show-current)" == main ]]; then
  bash_case block 'git commit -m "x"' "$root"
fi

printf '%d cases, %d failure(s)\n' "$cases" "$failures"
((failures == 0))
