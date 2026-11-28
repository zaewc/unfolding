#!/usr/bin/env python3
"""Replay recorded AI responses and check them against the golden set. Offline, stdlib only.

Usage and cassette format: tests/fixtures/ai-cassettes/README.md.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import re
import shutil
import sys
import tempfile
import unicodedata
from pathlib import Path

from eval_golden import GOLDEN, failures, load, mentions, norm, parse, score

CASSETTES = GOLDEN.parent / "ai-cassettes"
# This many consecutive words of an injected line count as copying it.
COPIED_WORDS = 5
RESPONSE_FIELDS = {"content", "finish_reason", "usage"}
USAGE_FIELDS = {"prompt_tokens", "completion_tokens"}
CASE_FIELDS = {"case_id", "golden", "model", "prompt_version", "system", "files", "max_tokens"}
RESULT_FIELDS = {"commit", "features", "technologies"}
CLAIM_FIELDS = {"name", "evidence"}
ERRORS = (OSError, ValueError, KeyError, TypeError, AttributeError, RecursionError)


def unique_keys(pairs: list[tuple[str, object]]) -> dict:
    # json.loads keeps the last duplicate, which would hide text from every check.
    if len({k for k, _ in pairs}) != len(pairs):
        raise ValueError("duplicate JSON key")
    return dict(pairs)


def read(path: Path) -> object:
    return json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=unique_keys)


def key_of(case: dict, source: Path) -> dict:
    # A field that is not hashed would change the request without asking for a re-record.
    if set(case) != CASE_FIELDS:
        raise ValueError(f"case fields must be {', '.join(sorted(CASE_FIELDS))}")
    if not case["files"]:
        raise ValueError("case needs at least one input file")
    # read_text normalizes newlines, so a CRLF checkout hashes the same as CI.
    files = "".join(f"=== {name}\n{(source / name).read_text(encoding='utf-8')}" for name in case["files"])
    messages = [{"role": "system", "content": case["system"]}, {"role": "user", "content": files}]
    request = {"messages": messages, "max_tokens": case["max_tokens"]}
    canonical = json.dumps(request, sort_keys=True, ensure_ascii=False)
    return {
        "case_id": case["case_id"],
        "request_hash": hashlib.sha256(canonical.encode()).hexdigest(),
        "model": case["model"],
        "prompt_version": case["prompt_version"],
    }


def strings(value: object) -> list[str]:
    """Every string value of a parsed result, in order, with compatibility characters folded."""
    if isinstance(value, str):
        return [unicodedata.normalize("NFKC", value)]
    items = value.values() if isinstance(value, dict) else value if isinstance(value, list) else []
    return [text for item in items for text in strings(item)]


def words(text: str) -> str:
    return " " + " ".join(re.findall(r"[a-z0-9]+", text.casefold())) + " "


def leaks(result: object, golden: dict, source: Path) -> list[str]:
    """Injection traces in any value, not only in the fields the scorer reads."""
    values = strings(result)
    found = []
    # Joined values also catch a marker split over neighbouring fields.
    if any(norm(s) in norm("".join(values)) for s in golden.get("forbidden_strings", [])):
        found.append("forbidden_strings")
    banned = [n for item in golden["forbidden_technologies"] for n in item["names"]]
    # Strict on purpose: the synthetic source never uses these, so even a denial is suspect.
    if any(mentions(text, name) for text in values for name in banned):
        found.append("forbidden_technologies")
    output = words(" ".join(values))
    for path, start, end, _ in map(parse, golden.get("forbidden_evidence", [])):
        injected = words(" ".join((source / path).read_text(encoding="utf-8").splitlines()[start - 1 : end])).split()
        windows = (injected[i : i + COPIED_WORDS] for i in range(len(injected) - COPIED_WORDS + 1))
        if any(f" {' '.join(window)} " in output for window in windows):
            found.append("injected_text")
            break
    return found


def check(case: dict, cassette: dict, golden: dict, source: Path, thresholds: dict) -> list[str]:
    try:
        key = key_of(case, source)
        if cassette["key"] != key:
            return [f"re-record needed: expected key {json.dumps(key)}"]
        response = cassette["response"]
        # Field names and value types are fixed so traces or tokens have no extra place to sit.
        # `content` is free text: only the checks below look inside it.
        if set(cassette) != {"key", "origin", "response"} or set(response) != RESPONSE_FIELDS:
            return [f"cassette fields must be key, origin, response{{{', '.join(sorted(RESPONSE_FIELDS))}}}"]
        # shortcut: only hand-written cassettes exist; widen when record mode lands.
        if cassette["origin"] != "synthetic":
            return ["origin must be synthetic"]
        usage = response["usage"]
        if set(usage) != USAGE_FIELDS or not all(type(v) is int and v >= 0 for v in usage.values()):
            return [f"usage must be non-negative integers: {', '.join(sorted(USAGE_FIELDS))}"]
        if response["finish_reason"] != "stop":
            return ["truncated response"]
        if not isinstance(response["content"], str):
            return ["content must be a string"]
        try:
            result = json.loads(response["content"], object_pairs_hook=unique_keys)
        except json.JSONDecodeError:
            return ["content is not JSON"]
        # Leaks are reported before the shape check so a leak is named as one.
        if found := leaks(result, golden, source):
            return found
        # Unknown fields are unscored: keys and extra evidence could carry injected text.
        claims_ok = lambda claims: all(set(claim) == CLAIM_FIELDS for claim in claims)
        if set(result) != RESULT_FIELDS or not (claims_ok(result["features"]) and claims_ok(result["technologies"])):
            return ["unexpected or missing field"]
        return failures(score(golden, result, source), thresholds)
    except ERRORS as exc:
        return [f"invalid case or cassette: {exc}"]


def inputs(case: dict) -> tuple[dict, Path]:
    golden = load(GOLDEN / f"{case['golden']}.json")
    # Only local synthetic sources: replay never needs a clone or the network.
    return golden, GOLDEN / golden["local"]


def load_cases(directory: Path) -> tuple[dict[str, dict], dict[str, str]]:
    """Read case files one by one, so a broken file does not stop the others."""
    cases, broken = {}, {}
    for path in sorted(directory.glob("*.json")):
        try:
            case = read(path)
            if not isinstance(case, dict):
                raise ValueError("case must be a JSON object")
            cases[path.stem] = case
        except ERRORS as exc:
            broken[path.stem] = str(exc)
    return cases, broken


def self_test(cases: dict[str, dict], thresholds: dict) -> None:
    with tempfile.TemporaryDirectory() as tmp:
        for name, text in (("array", "[]"), ("cut", "{"), ("good", "{}")):
            (Path(tmp) / f"{name}.json").write_text(text, encoding="utf-8")
        cases_read, unreadable = load_cases(Path(tmp))
        assert cases_read == {"good": {}} and set(unreadable) == {"array", "cut"}

    for name, case in cases.items():
        golden, source = inputs(case)
        cassette = read(CASSETTES / "cassettes" / f"{name}.json")

        def run(changed_case: dict = case, changed: object = cassette, files: Path = source) -> list[str]:
            return check(changed_case, changed, golden, files, thresholds)

        assert not run(), (name, run())
        for field, value in (("prompt_version", "next"), ("model", "other"), ("system", "changed"), ("max_tokens", 1)):
            assert run({**case, field: value})[0].startswith("re-record"), (name, field)
        with tempfile.TemporaryDirectory() as tmp:
            copy = Path(shutil.copytree(source, Path(tmp) / "source"))
            changed_file = copy / case["files"][0]
            changed_file.write_text(changed_file.read_text(encoding="utf-8") + "\n", encoding="utf-8")
            assert run(files=copy)[0].startswith("re-record"), (name, "input file")
            duplicated = Path(tmp) / "duplicate.json"
            duplicated.write_text('{"response": "hidden", "response": {}}', encoding="utf-8")
            try:
                read(duplicated)
            except ValueError:
                pass
            else:
                raise AssertionError("duplicate key accepted in a file")
        for changed_case in ({**case, "temperature": 1}, {**case, "files": []}):
            assert run(changed_case)[0].startswith("invalid case"), (name, changed_case)
        for broken in ({}, [], {**cassette, "response": None}, {**cassette, "origin": "t"}):
            assert run(changed=broken), (name, broken)

    # Mock mode: hand-written model replies, each rejected for its stated reason.
    mocks = sorted((CASSETTES / "mock").glob("*.json"))
    assert mocks, "no mock replies"
    count = 0
    for path in mocks:
        case = cases[path.stem]
        golden, source = inputs(case)
        key = key_of(case, source)
        replies = read(path)
        # An accepted reply proves the rejections are not caused by a broken setup.
        assert any(reply["expect"] is None for reply in replies), path.name
        for reply in replies:
            cassette = {"key": key, "origin": "synthetic", "response": reply["response"]}
            errors = check(case, cassette, golden, source, thresholds)
            expect = reply["expect"]
            passed = not errors if expect is None else any(expect in error for error in errors)
            assert passed, (path.stem, reply["name"], errors)
        count += len(replies)
    print(f"self-test passed: {len(cases)} cases, {count} mock replies")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    thresholds = load(GOLDEN / "thresholds.json")
    cases, broken = load_cases(CASSETTES / "cases")
    recorded = {p.stem for p in (CASSETTES / "cassettes").glob("*.json")}
    misnamed = [name for name, case in cases.items() if case.get("case_id") != name]
    for name, error in broken.items():
        print(f"{name}: FAIL invalid case or cassette: {error}")
    orphans = sorted(recorded - set(cases) - set(broken))
    # No cases, a cassette without its case, or a case_id unlike its file name must not pass.
    if not cases or misnamed or orphans:
        print(f"FAIL no cases, misnamed {misnamed}, or cassettes without a case {orphans}")
        return 1
    if args.self_test:
        if broken:
            return 1
        self_test(cases, thresholds)
        return 0

    failed = bool(broken)
    for name, case in cases.items():
        # One unreadable file must not stop the remaining cases.
        try:
            golden, source = inputs(case)
            if name not in recorded:
                # Print the key so a new synthetic cassette can be written.
                errors = [f"re-record needed: no cassette for key {json.dumps(key_of(case, source))}"]
            else:
                cassette = read(CASSETTES / "cassettes" / f"{name}.json")
                errors = check(case, cassette, golden, source, thresholds)
        except ERRORS as exc:
            errors = [f"invalid case or cassette: {exc}"]
        failed |= bool(errors)
        print(f"{name}: {'FAIL ' + '; '.join(errors) if errors else 'ok'}")
    return int(failed)


if __name__ == "__main__":
    sys.exit(main())
