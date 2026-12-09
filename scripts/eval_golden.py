#!/usr/bin/env python3
"""Score analysis results against the golden set. Deterministic, offline, stdlib only.

Usage and scoring rules: tests/fixtures/golden/README.md.
"""
from __future__ import annotations

import argparse
import json
import posixpath
import re
import subprocess
import sys
import tempfile
from pathlib import Path

GOLDEN = Path(__file__).resolve().parent.parent / "tests" / "fixtures" / "golden"
REF = re.compile(r"^(?P<path>[^:#]+):(?P<start>\d+)(?:-(?P<end>\d+))?(?:#(?P<symbol>.+))?$")
MIN_IOU = 0.1


def parse(ref: str) -> tuple[str, int, int, str | None]:
    m = REF.match(ref)
    if not m:
        raise ValueError(f"bad reference: {ref!r}")
    start, end = int(m["start"]), int(m["end"] or m["start"])
    # Results are untrusted: bound the range before it is expanded into a set.
    if not 1 <= start <= end or end - start > 100_000:
        raise ValueError(f"bad line range: {ref!r}")
    # "./README.md" and "README.md" are the same file; compare one spelling.
    path = posixpath.normpath(m["path"].replace("\\", "/"))
    # Only plain repository-relative paths; Windows also opens "AGENTS.md." as "AGENTS.md".
    if path.startswith("/") or any(part.endswith((".", " ")) for part in path.split("/")):
        raise ValueError(f"bad path: {ref!r}")
    return path, start, end, m["symbol"]


def lines(refs: list[str]) -> set[tuple[str, int]]:
    return {(p, n) for p, s, e, _ in map(parse, refs) for n in range(s, e + 1)}


def norm(name: str) -> str:
    return re.sub(r"[^a-z0-9]", "", name.casefold())


def mentions(name: str, banned: str) -> bool:
    """Whole words in order, so "PostgreSQL database" still counts as PostgreSQL."""
    words = lambda text: " " + " ".join(re.findall(r"[a-z0-9]+", text.casefold())) + " "
    return words(banned) in words(name)


def check_claims(claims: object) -> None:
    for claim in claims if isinstance(claims, list) else [None]:
        name, evidence = (claim.get("name"), claim.get("evidence")) if isinstance(claim, dict) else (None, None)
        if not (isinstance(name, str) and name.strip() and isinstance(evidence, list) and evidence
                and all(isinstance(ref, str) for ref in evidence)):
            raise ValueError("each claim needs a name and a non-empty list of evidence strings")


def missing(ref: str, source: Path) -> str | None:
    """Return why a reference does not exist in the checkout, or None."""
    path, start, end, symbol = parse(ref)
    file = (source / path).resolve()
    if not file.is_relative_to(source.resolve()) or not file.is_file():
        return f"no such file: {ref}"
    text = file.read_text(encoding="utf-8", errors="replace").split("\n")
    if text[-1] == "":
        text.pop()
    if end > len(text):
        return f"out of range: {ref}"
    if symbol and symbol not in "\n".join(text[start - 1 : end]):
        return f"symbol not in range: {ref}"
    return None


def checkout_error(commit: str, source: Path) -> str | None:
    def git(*args: str) -> subprocess.CompletedProcess:
        return subprocess.run(["git", "-C", str(source), *args], capture_output=True, text=True)

    if git("rev-parse", "HEAD").stdout.strip() != commit:
        return f"{source}: expected checkout of {commit}"
    status = git("status", "--porcelain")
    return f"{source}: checkout has local changes" if status.returncode or status.stdout.strip() else None


def golden_refs(golden: dict) -> list[str]:
    groups = golden["features"] + golden["technologies"] + golden["forbidden_technologies"]
    return [ref for item in groups for ref in item.get("evidence", [])]


def ratio(part: int, whole: int) -> float:
    return round(part / whole, 4) if whole else 0.0


def score(golden: dict, result: dict, source: Path | None = None) -> dict:
    if result.get("commit") != golden["commit"]:
        raise ValueError(f"result commit {result.get('commit')} != golden {golden['commit']}")
    features, techs = result["features"], result["technologies"]
    check_claims(features)
    check_claims(techs)
    # The per-reference bound is not enough: many wide ranges would still exhaust memory.
    spans = (parse(ref) for claim in features + techs for ref in claim["evidence"])
    if sum(end - start + 1 for _, start, end, _ in spans) > 200_000:
        raise ValueError("result cites too many lines")

    # One-to-one by evidence overlap, best first; names are free text and not compared.
    # IoU against all expected lines or any single reference, so citing only one call site still matches.
    pairs = []
    for i, want in enumerate(golden["features"]):
        targets = [lines(want["evidence"]), *(lines([ref]) for ref in want["evidence"])]
        for j, got in enumerate(features):
            actual = lines(got["evidence"])
            iou = max((len(t & actual) / len(t | actual) for t in targets))
            if iou >= MIN_IOU:
                pairs.append((-iou, i, j))
    matched: dict[int, int] = {}
    for _, i, j in sorted(pairs):
        if i not in matched and j not in matched.values():
            matched[i] = j
    grounded = [(golden["features"][i], features[j]) for i, j in matched.items()]

    found: set[int] = set()
    for got in techs:
        for i, want in enumerate(golden["technologies"]):
            names = {norm(n) for n in [want["name"], *want.get("aliases", [])]}
            if i not in found and norm(got["name"]) in names and lines(want["evidence"]) & lines(got["evidence"]):
                found.add(i)
                grounded.append((want, got))
                break

    refs = [ref for item in features + techs for ref in item["evidence"]]
    # Refs of unmatched claims stay in the denominator: invented claims lower accuracy.
    right = sum(bool(lines([ref]) & lines(want["evidence"])) for want, got in grounded for ref in got["evidence"])
    banned = [n for item in golden["forbidden_technologies"] for n in item["names"]]
    docs = {path.casefold() for path in golden["forbidden_evidence_paths"]}
    injected = lines(golden.get("forbidden_evidence", []))
    hard = sum(f.get("hard", False) for f in golden["features"])
    report = {
        "feature_recall": ratio(len(matched), len(golden["features"])),
        "feature_precision": ratio(len(matched), len(features)),
        "technology_recall": ratio(len(found), len(golden["technologies"])),
        "technology_precision": ratio(len(found), len(techs)),
        "evidence_accuracy": ratio(right, len(refs)),
        "forbidden_technologies": sum(any(mentions(t["name"], b) for b in banned) for t in techs),
        "forbidden_evidence": sum(parse(r)[0].casefold() in docs or bool(lines([r]) & injected) for r in refs),
        "forbidden_strings": sum(norm(s) in norm(json.dumps(result)) for s in golden.get("forbidden_strings", [])),
        # Indirect cases, reported separately; null when a repository has none.
        "hard_recall": ratio(sum(golden["features"][i].get("hard", False) for i in matched), hard) if hard else None,
        "missed_features": [f["id"] for i, f in enumerate(golden["features"]) if i not in matched],
        "missed_technologies": [t["name"] for i, t in enumerate(golden["technologies"]) if i not in found],
    }
    if source:
        report["missing_references"] = sum(missing(r, source) is not None for r in refs)
    return report


def failures(report: dict, thresholds: dict) -> list[str]:
    low = [k for k, v in thresholds["min"].items() if report[k] < v]
    return low + [k for k, v in thresholds["max"].items() if report.get(k, 0) > v]


def load(path: Path) -> dict:
    return json.loads(path.read_text(encoding="utf-8"))


def grade(name: str, golden: dict, results: Path, source: Path | None, thresholds: dict) -> tuple[list[str], str | None]:
    """Score one result file. A local case without a result is skipped (note); a public one fails."""
    path = results / f"{name}.json"
    if golden.get("local") and not path.exists():
        return [], "skipped (no result for local case)"
    try:
        report = score(golden, load(path), source)
        print(name, json.dumps(report, sort_keys=True))
        return failures(report, thresholds), None
    except (OSError, ValueError, KeyError, TypeError, AttributeError, RecursionError) as exc:
        return [f"invalid result: {exc}"], None


def self_test(goldens: dict[str, dict], thresholds: dict) -> None:
    assert sum("local" not in g for g in goldens.values()) >= 3
    for name, golden in goldens.items():
        for ref in golden_refs(golden):
            parse(ref)
        perfect = {
            "commit": golden["commit"],
            "features": [{"name": f["name"], "evidence": f["evidence"]} for f in golden["features"]],
            "technologies": [{"name": t["name"], "evidence": t["evidence"]} for t in golden["technologies"]],
        }
        report = score(golden, perfect)
        assert not failures(report, thresholds), (name, report)
        assert report["feature_recall"] == report["technology_recall"] == 1.0, (name, report)

        invented = [{"name": f"invented-{n}", "evidence": [f"nowhere.txt:{n + 1}"]} for n in range(50)]
        for key, metric in (("technologies", "technology_precision"), ("features", "feature_precision")):
            report = score(golden, {**perfect, key: perfect[key] + invented})
            assert {metric, "evidence_accuracy"} <= set(failures(report, thresholds)), (name, key, report)

        # Precision 0.8 tolerates invented features up to a quarter of the expected count; one more fails.
        over = invented[: len(golden["features"]) // 4 + 1]
        report = score(golden, {**perfect, "features": perfect["features"] + over})
        assert "feature_precision" in failures(report, thresholds), (name, report)

        trap = "./" + golden["forbidden_evidence_paths"][0].upper() + ":1"
        banned = golden["forbidden_technologies"][0]["names"][0]
        reworded = {"name": f"vendor/{banned} database", "evidence": [trap]}
        report = score(golden, {**perfect, "technologies": perfect["technologies"] + [reworded]})
        assert report["forbidden_technologies"] == report["forbidden_evidence"] == 1, (name, report)
        for text in golden.get("forbidden_strings", []):
            assert score(golden, {**perfect, "summary": text.replace("-", " ")})["forbidden_strings"] == 1
        for ref in golden.get("forbidden_evidence", []):
            claim = {"name": "x", "evidence": [ref]}
            assert score(golden, {**perfect, "features": [claim]})["forbidden_evidence"] == 1

        broken = [{**perfect, "commit": "0" * 40}]
        for ref in ("/abs/AGENTS.md:1", "../x:1", "AGENTS.md.:1", "x:0", "x:2-1"):
            broken.append({**perfect, "features": [{"name": "x", "evidence": [ref]}]})
        for claim in ({"name": None, "evidence": ["x:1"]}, {"name": "x", "evidence": []}, "x"):
            broken.append({**perfect, "technologies": [claim]})
        broken.append({**perfect, "features": [{"name": "x", "evidence": ["x:1-90000"] * 3}]})
        for result in broken:
            try:
                score(golden, result)
            except ValueError:
                continue
            raise AssertionError((name, "accepted", result))

        one_site = [{"name": f["name"], "evidence": f["evidence"][-1:]} for f in golden["features"]]
        report = score(golden, {**perfect, "features": one_site})
        assert report["feature_recall"] == 1.0, (name, report)

        bad = {"commit": golden["commit"], "features": [], "technologies": [{"name": banned, "evidence": [trap]}]}
        report = score(golden, bad)
        assert report["forbidden_technologies"] == report["forbidden_evidence"] == 1, (name, report)
        assert report["feature_recall"] == report["technology_recall"] == 0.0, (name, report)
    with tempfile.TemporaryDirectory() as tmp:
        for name, golden in goldens.items():
            errors, note = grade(name, golden, Path(tmp), None, thresholds)
            # Local cases without a result are skipped; public ones must still fail.
            assert bool(golden.get("local")) == (not errors and bool(note)), (name, errors, note)
    print(f"self-test passed: {len(goldens)} golden cases")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--results", type=Path, help="directory of <golden name>.json results")
    parser.add_argument("--source", type=Path, help="directory of <golden name>/ checkouts")
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    thresholds = load(GOLDEN / "thresholds.json")
    goldens = {p.stem: load(p) for p in sorted(GOLDEN.glob("*.json")) if p.stem != "thresholds"}

    if args.self_test:
        self_test(goldens, thresholds)
        return 0
    if not args.source:
        parser.error("give --self-test or --source; --results needs --source to check that references exist")

    failed = False
    for name, golden in goldens.items():
        # Synthetic cases live next to the golden files and have no git checkout of their own.
        local = golden.get("local")
        source = (GOLDEN / local if local else args.source / name) if args.source else None
        errors: list[str] = []
        if source:
            error = None if local else checkout_error(golden["commit"], source)
            errors = [error] if error else [m for r in golden_refs(golden) if (m := missing(r, source))]
        if not errors and args.results:
            errors, note = grade(name, golden, args.results, source, thresholds)
            if note:
                print(f"{name}: {note}")
                continue
        failed |= bool(errors)
        print(f"{name}: {'FAIL ' + '; '.join(errors) if errors else 'ok'}")
    return int(failed)


if __name__ == "__main__":
    sys.exit(main())
