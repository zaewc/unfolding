#!/usr/bin/env python3
"""Fail when an AI prompt or its reply format changes without a new version. Offline, stdlib only.

Every Rust file under crates/domain/src with a prompt constant must have one `SYSTEM_PROMPT`
and one public `*_VERSION` constant. The lock file maps every version ever used to a
fingerprint of the prompt text and of all types the file deserializes. After raising the
version, run with `--update`: it only adds versions, so an old one cannot be reused either.

Not covered: reply types defined in another file (`feature::Candidate` of the mapper), how
the user message is built, checks written as code, the shared repair note in ai/output.rs,
and the model settings. Raise the version by hand for those.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import re
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SOURCES = ROOT / "crates" / "domain" / "src"
LOCK = ROOT / "tests" / "fixtures" / "ai-prompt-versions.json"

DECLARED = re.compile(r"\b(?:const|static)\s+\w*PROMPT\w*\s*:")
PROMPT = re.compile(r'const SYSTEM_PROMPT: &str\s*=\s*"((?:[^"\\]|\\.)*)";', re.S)
VERSION = re.compile(r'^pub const \w*_VERSION: &str\s*=\s*"([^"]+)";', re.M)
# A deserialized type, up to its `;` or the brace at the indentation where it starts.
REPLY = re.compile(r"^([ \t]*)#\[derive\([^)]*\bDeserialize\b[^)]*\)\](?:[^;{]*;|.*?^\1\})", re.S | re.M)


def fingerprint(text: str, prompt: str) -> str:
    # Comments, spacing and trailing commas in the types are not a change. The prompt goes
    # first: it may contain comment marks.
    text = re.sub(r"//[^\n]*|/\*.*?\*/", "", text.replace(prompt, ""), flags=re.S)
    types = ["".join(found.group().split()) for found in REPLY.finditer(text)]
    types = [re.sub(r",(?=[})])", "", found) for found in types]
    # Neither is rewrapping: a backslash at a line end joins lines in Rust.
    prompt = re.sub(r"\\\n\s*", "", prompt)
    return hashlib.sha256(json.dumps([prompt, types], ensure_ascii=False).encode()).hexdigest()


def scan(sources: Path) -> tuple[dict[str, str], list[str]]:
    """Fingerprint by version, and files that cannot be checked."""
    found, errors = {}, []
    for path in sorted(sources.rglob("*.rs")):
        text = path.read_text(encoding="utf-8")
        declared = len(DECLARED.findall(text))
        if not declared:
            continue
        name = path.relative_to(sources).as_posix()
        prompts, versions = PROMPT.findall(text), VERSION.findall(text)
        if not declared == len(prompts) == len(versions) == 1:
            errors.append(f"{name}: need one SYSTEM_PROMPT literal and one public *_VERSION constant")
        elif versions[0] in found:
            errors.append(f"{name}: version {versions[0]} is used by another prompt")
        else:
            found[versions[0]] = fingerprint(text, prompts[0])
    return found, errors


def changes(found: dict[str, str], lock: dict[str, str]) -> tuple[list[str], list[str]]:
    """(recorded with another fingerprint, not recorded yet)."""
    reused = [v for v in sorted(found) if v in lock and lock[v] != found[v]]
    return reused, [v for v in sorted(found) if v not in lock]


def self_test() -> None:
    source = (
        'pub const X_VERSION: &str = "x-v1";\n'
        'const SYSTEM_PROMPT: &str = "Reply with \\"a\\" /* . \\\n    Nothing else.";\n'
        "#[derive(Deserialize)]\n#[serde(deny_unknown_fields)]\nstruct Reply {\n    a: String, // note\n}\n"
        "#[derive(Deserialize)]\nstruct Id(u32);\n"
        "mod inner {\n    #[derive(Deserialize)]\n    struct Part {\n        n: u8,\n    }\n}\n"
        "fn unrelated() {\n}\n"
    )

    def one(text: str) -> tuple[dict[str, str], list[str]]:
        with tempfile.TemporaryDirectory() as tmp:
            (Path(tmp) / "x.rs").write_text(text, encoding="utf-8")
            (Path(tmp) / "other.rs").write_text("fn main() {}\n", encoding="utf-8")
            return scan(Path(tmp))

    def edit(old: str, new: str) -> str:
        assert source.count(old) == 1, old
        return source.replace(old, new)

    lock, errors = one(source)
    assert list(lock) == ["x-v1"] and not errors
    for same in (
        edit("\\\n    Nothing", "Nothing"),
        edit("a: String, // note", "/* note */ a:  String"),
        edit("fn unrelated() {", "fn unrelated() { work();"),
    ):
        assert changes(one(same)[0], lock) == ([], []), same
    for old, new in (("Nothing else", "Nothing"), ("a: String", "b: String"), ("Id(u32)", "Id(u64)"), ("n: u8", "n: u16")):
        changed = edit(old, new)
        assert changes(one(changed)[0], lock) == (["x-v1"], []), new
        raised = changed.replace("x-v1", "x-v2")
        assert changes(one(raised)[0], lock) == ([], ["x-v2"]), new
        # Going back to an old version is fine only with the old prompt.
        history = lock | one(raised)[0]
        assert changes(lock, history) == ([], []) and changes(one(changed)[0], history) == (["x-v1"], [])
    for unchecked in (
        edit("pub const X_VERSION", "const OTHER"),
        edit('= "Reply', '= concat!("Reply'),
        edit("const SYSTEM_PROMPT: &str", "const PROMPT: &str"),
        edit("const SYSTEM_PROMPT: &str", "static SYSTEM_PROMPT: &'static str"),
        source + 'const SECOND_PROMPT: &str = "b";\n',
    ):
        assert one(unchecked)[1], unchecked
    print("self-test passed")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--update", action="store_true", help="record new versions in the lock file")
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        self_test()
        return 0
    found, errors = scan(SOURCES)
    lock = json.loads(LOCK.read_text(encoding="utf-8")) if LOCK.exists() else {}
    reused, missing = changes(found, lock)
    errors += [f"{v}: the prompt or reply format changed; raise the *_VERSION constant" for v in reused]
    if args.update and not errors:
        LOCK.write_text(json.dumps(lock | found, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    elif missing and not args.update:
        errors += [f"{v}: not recorded; run python3 scripts/check_prompt_versions.py --update" for v in missing]
    for error in errors:
        print(error)
    if not errors:
        print(f"check_prompt_versions: {len(found)} prompts match their versions")
    return int(bool(errors))


if __name__ == "__main__":
    sys.exit(main())
