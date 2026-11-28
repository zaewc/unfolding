# CLAUDE.md

@AGENTS.md

## Claude Code specifics

- Hooks in `.claude/hooks/` block hard-rule violations before they run; the message
  says how to fix it. Fix the cause; never work around a hook.
- Skills in `.claude/skills/` hold step-by-step procedures (product design,
  architecture changes, AI analysis). Load one with the Skill tool when the task
  matches; do not copy its content into context otherwise.
- Use the `rule-reviewer` subagent (if present in `.claude/agents/`) on the staged diff
  before opening a PR that touches more than one file.
- For web lookups, prefer official documentation and record findings that change a
  decision in the relevant doc with the check date.
