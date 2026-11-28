#!/usr/bin/env bash
# PreToolUse guard for file edits. Refuses edits that break a hard rule in
# AGENTS.md, with the fix in the message. Exit 2 blocks and shows stderr to the
# agent. Fails open on its own errors; CI remains the boundary.
set -uo pipefail

command -v jq >/dev/null || exit 0
input=$(cat)
file=$(jq -r '.tool_input.file_path // .tool_input.notebook_path // empty' <<<"$input" 2>/dev/null) || exit 0
new=$(jq -r '[.tool_input.content, .tool_input.new_string,
  (.tool_input.edits // [] | .[].new_string)] | map(select(. != null)) | join("\n")' \
  <<<"$input" 2>/dev/null) || exit 0
[[ -n "$file" && -n "${CLAUDE_PROJECT_DIR:-}" ]] || exit 0

# Only files of this project (any worktree of it) are checked.
dir=$(dirname "$file")
while [[ ! -d "$dir" ]]; do dir=$(dirname "$dir"); done
common() { git -C "$1" rev-parse --path-format=absolute --git-common-dir 2>/dev/null; }
[[ "$(common "$dir")" == "$(common "$CLAUDE_PROJECT_DIR")" ]] || exit 0
top=$(git -C "$dir" rev-parse --show-toplevel 2>/dev/null) || exit 0
rel=${file#"$top"/}
name=$(basename "$file")

block() {
  printf 'Blocked by .claude/hooks/guard-edit.sh (%s): %s\nFix: %s\n' "$rel" "$1" "$2" >&2
  exit 2
}

# --- Secrets never pass through an agent. ---
if [[ "$name" =~ ^\.env($|\.) && "$name" != ".env.example" ]] ||
  [[ "$name" =~ \.(pem|p8|p12|key|keystore|jks)$ ]]; then
  block "secrets and keys are never written by an agent." \
    "Ask the owner to change this file; reference secrets by name only."
fi

# --- Lockfiles are written by their package manager. ---
case $name in
  Cargo.lock | pnpm-lock.yaml | package-lock.json | yarn.lock)
    block "lockfiles are written by the package manager." \
      "Edit the manifest, then run the package manager to update the lockfile." ;;
esac

# --- No attribution in committed text (the hook tests quote it on purpose). ---
shopt -s nocasematch
if [[ "$rel" != .claude/hooks/* && "$new" =~ co-authored-by:[[:space:]]*claude ]]; then
  shopt -u nocasematch
  block "AI attribution lines are not allowed." "Remove the Co-Authored-By line."
fi
shopt -u nocasematch

exit 0
