#!/usr/bin/env python3
"""Fail when `permit_synthetic` is used in crate source (#511). Stdlib only.

`Gate::permit_synthetic` skips the consent check, so only `tests/` directories
and eval tools (the golden tests under `crates/*/tests`) may call it. Any
reference in `crates/*/src` other than its definition fails, including inline
`#[cfg(test)]` modules: put such tests under `tests/`. Comments and strings count
too, so nothing hides a call; name it differently in prose.
"""
from __future__ import annotations

import argparse
import re
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DEFINITION = "crates/domain/src/consent.rs"
USE = re.compile(r"\bpermit_synthetic\b")
DEF = re.compile(r"\bfn\s+permit_synthetic\b")


def violations(root: Path) -> list[str]:
    found = []
    for path in sorted(root.glob("crates/*/src/**/*.rs")):
        rel = path.relative_to(root).as_posix()
        for n, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
            # Drop only the definition token; anything else on that line still counts.
            if USE.search(DEF.sub("", line) if rel == DEFINITION else line):
                found.append(f"{rel}:{n}: {line.strip()}")
    return found


def self_test() -> None:
    cases = {
        "crates/domain/src/consent.rs": (
            "pub const fn permit_synthetic(&self) {}\nlet p = self.permit_synthetic(i);\n"
            "let q = g.permit_synthetic(i); // fn permit_synthetic\n",
            2,
        ),
        "crates/domain/src/gate.rs": ("let p = gate.permit_synthetic(i); // fn permit_synthetic\n", 1),
        "crates/domain/src/lib.rs": ('let u = "https://x"; GATE.permit_synthetic(i);\n// see check_permit_synthetic.py\n', 1),
        "crates/domain/src/ai/mod.rs": ("let p = GATE.permit_synthetic(item);\n", 1),
        "crates/app/src/main.rs": ("/* Gate::permit_synthetic( */\nlet f = Gate::permit_synthetic;\n", 2),
        "crates/app/src/jobs.rs": ("#[cfg(test)]\nmod t { const P: X = G.permit_synthetic(I); }\n", 1),
        "crates/app/src/other.rs": ("fn permit_synthetic() {}\n", 1),
        "crates/domain/tests/ai.rs": ("const P: X = GATE.permit_synthetic(I);\n", 0),
    }
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        for rel, (body, _) in cases.items():
            (root / rel).parent.mkdir(parents=True, exist_ok=True)
            (root / rel).write_text(body, encoding="utf-8")
        got = violations(root)
        for rel, (_, want) in cases.items():
            hits = [v for v in got if v.startswith(rel + ":")]
            assert len(hits) == want, f"{rel}: want {want}, got {hits}"
        assert "crates/app/src/main.rs:1:" in " ".join(got), got
        assert "crates/domain/src/consent.rs:2:" in " ".join(got), got
        assert "crates/domain/src/consent.rs:3:" in " ".join(got), got
    print(f"self-test passed: {len(cases)} cases")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--self-test", action="store_true")
    if parser.parse_args().self_test:
        self_test()
        return 0
    found = violations(ROOT)
    for v in found:
        print(f"permit_synthetic outside tests: {v}", file=sys.stderr)
    if found:
        print("Move the call under tests/ or use Gate::permit with a consent snapshot (#511).", file=sys.stderr)
        return 1
    print("permit_synthetic: no use in crates/*/src")
    return 0


if __name__ == "__main__":
    sys.exit(main())
