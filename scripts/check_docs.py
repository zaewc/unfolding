#!/usr/bin/env python3
"""Repository documentation checks. Standard library only.

1. Relative Markdown links resolve to existing files.
2. Project skills (.claude/skills/<name>/SKILL.md) follow frontmatter rules.
3. No credential-shaped strings are committed.
"""
from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SKIP_DIRS = {".git", "node_modules", "target", ".next", "dist"}
TEXT_SUFFIXES = {".md", ".py", ".yml", ".yaml", ".toml", ".json", ".ts", ".tsx", ".js", ".rs", ".sql", ".txt", ""}

FENCE = re.compile(r"```.*?```", re.S)
INLINE_CODE = re.compile(r"`[^`\n]*`")
LINK = re.compile(r"(?<!!)\[[^\]]*\]\(([^)\s]+)(?:\s+\"[^\"]*\")?\)")

SKILL_NAME = re.compile(r"^[a-z0-9-]{1,64}$")
RESERVED = ("anthropic", "claude")
SKILL_MAX_LINES = 500
DESC_MAX = 1024

# Built by concatenation so this file does not match itself.
SECRET_PATTERNS = [
    re.compile("sk" + r"-[A-Za-z0-9_\-]{40,}"),
    re.compile("gh" + r"[pousr]_[A-Za-z0-9]{36,}"),
    re.compile("github" + r"_pat_[A-Za-z0-9_]{40,}"),
    re.compile("AK" + r"IA[0-9A-Z]{16}"),
    re.compile("-----BEGIN " + r"(?:RSA |EC |OPENSSH |DSA )?PRIVATE KEY-----"),
]


def iter_files():
    for p in ROOT.rglob("*"):
        if p.is_file() and not any(part in SKIP_DIRS for part in p.relative_to(ROOT).parts):
            yield p


def check_links(path: Path, text: str, errors: list[str]) -> None:
    body = INLINE_CODE.sub("", FENCE.sub("", text))
    for target in LINK.findall(body):
        if re.match(r"^[a-z][a-z0-9+.-]*:", target) or target.startswith("#"):
            continue
        rel = target.split("#", 1)[0]
        if not rel:
            continue
        resolved = (ROOT / rel.lstrip("/")) if rel.startswith("/") else (path.parent / rel)
        if not resolved.exists():
            errors.append(f"{path.relative_to(ROOT)}: broken link -> {target}")


def parse_frontmatter(text: str) -> tuple[dict[str, str], str] | None:
    if not text.startswith("---\n"):
        return None
    end = text.find("\n---", 4)
    if end == -1:
        return None
    fields: dict[str, str] = {}
    key = None
    for line in text[4:end].splitlines():
        m = re.match(r"^([A-Za-z0-9_-]+):\s*(.*)$", line)
        if m:
            key = m.group(1)
            fields[key] = m.group(2).strip().strip('"').strip("'")
        elif key and line.startswith((" ", "\t")):
            fields[key] = (fields[key] + " " + line.strip()).strip()
    return fields, text[end + 4 :]


def check_skill(path: Path, text: str, errors: list[str]) -> None:
    rel = path.relative_to(ROOT)
    parsed = parse_frontmatter(text)
    if parsed is None:
        errors.append(f"{rel}: missing YAML frontmatter")
        return
    fm, body = parsed
    name = fm.get("name", "")
    desc = fm.get("description", "")
    if not SKILL_NAME.match(name):
        errors.append(f"{rel}: name must be 1-64 chars of [a-z0-9-]")
    if any(w in name for w in RESERVED):
        errors.append(f"{rel}: name contains a reserved word")
    if name != path.parent.name:
        errors.append(f"{rel}: name '{name}' must equal directory '{path.parent.name}'")
    if not desc:
        errors.append(f"{rel}: description is required")
    elif len(desc) > DESC_MAX:
        errors.append(f"{rel}: description is {len(desc)} chars (max {DESC_MAX})")
    if "<" in desc and ">" in desc:
        errors.append(f"{rel}: description must not contain XML tags")
    lines = body.count("\n") + 1
    if lines > SKILL_MAX_LINES:
        errors.append(f"{rel}: body is {lines} lines (max {SKILL_MAX_LINES})")


def check_secrets(path: Path, text: str, errors: list[str]) -> None:
    for pat in SECRET_PATTERNS:
        if pat.search(text):
            errors.append(f"{path.relative_to(ROOT)}: credential-shaped string ({pat.pattern[:12]}...)")


def main() -> int:
    errors: list[str] = []
    for path in iter_files():
        if path.suffix not in TEXT_SUFFIXES:
            continue
        try:
            text = path.read_text(encoding="utf-8")
        except UnicodeDecodeError:
            continue
        check_secrets(path, text, errors)
        if path.suffix == ".md":
            check_links(path, text, errors)
            if path.name == "SKILL.md" and path.parent.parent == ROOT / ".claude" / "skills":
                check_skill(path, text, errors)
    for e in errors:
        print(f"error: {e}")
    print(f"check_docs: {len(errors)} error(s)")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
