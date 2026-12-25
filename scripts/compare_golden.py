#!/usr/bin/env python3
"""Compare golden-set results from before and after a prompt or model change. Offline, stdlib only.

    python3 scripts/compare_golden.py --before OLD [OLD2 ...] --after NEW [NEW2 ...] --source CHECKOUTS

Each directory holds one run: a <golden name>.json per public repository. Several runs of one
side are averaged, because a single run varies a lot. Prints every metric with its change and
fails on a regression. The rules and the exception procedure: tests/fixtures/golden/README.md.
"""
from __future__ import annotations

import argparse
import copy
import sys
import tempfile
from json import dumps
from pathlib import Path

from eval_golden import GOLDEN, checkout_error, load, parse, score

QUALITY = ["feature_recall", "feature_precision", "technology_recall", "technology_precision",
           "evidence_accuracy", "evidence_pass_rate"]
COUNTS = ["forbidden_technologies", "forbidden_evidence", "forbidden_strings", "missing_references"]
RUN_COSTS = ["repair_rate", "credits_per_call"]
RUN_FIELDS = {"model", "versions", "calls", "repairs", "micro_credits", "unknown_charges",
              "kept", "removed", "omitted_files", "unsummarized"}
ERRORS = (OSError, ValueError, KeyError, TypeError, AttributeError, RecursionError)
Report = dict[str, float]


def check_metadata_only(result: dict) -> None:
    """Results are kept and shared, so they may hold names and line references but no code.

    A second look only: the measurement writes nothing else, and one short line of code in a
    name or symbol would pass here."""
    if not {"commit", "features", "technologies"} <= set(result) <= {"commit", "features", "technologies", "run"}:
        raise ValueError("unexpected field in the result")
    for claim in result["features"] + result["technologies"]:
        if set(claim) != {"name", "evidence"}:
            raise ValueError("a claim may only have a name and evidence")
        for text in (claim["name"], *claim["evidence"]):
            if len(text) > 300 or not text.isprintable():
                raise ValueError("a name or reference is too long or has more than one line")
        for ref in claim["evidence"]:
            symbol = parse(ref)[3]
            if symbol and (len(symbol) > 100 or any(c in ";{}" for c in symbol)):
                raise ValueError("a reference symbol looks like code")
    run = result.get("run", {})
    if not set(run) <= RUN_FIELDS:
        raise ValueError("unexpected field in run")
    labels = [run.get("model", ""), *run.get("versions", [])]
    if any(not isinstance(v, str) or len(v) > 100 or not v.isprintable() for v in labels):
        raise ValueError("run labels must be short text")
    if any(type(v) is not int or v < 0 for k, v in run.items() if k not in ("model", "versions")):
        raise ValueError("run counts must be non-negative integers")


def measure(golden: dict, result: dict, source: Path | None) -> Report:
    check_metadata_only(result)
    report = {k: v for k, v in score(golden, result, source).items() if k in QUALITY + COUNTS}
    # Results written before the `run` block existed have no such numbers; they are not compared.
    run = result.get("run", {})
    if run.get("calls"):
        report["repair_rate"] = run["repairs"] / run["calls"]
        if not run["unknown_charges"]:
            report["credits_per_call"] = run["micro_credits"] / 1_000_000 / run["calls"]
    if run and run["kept"] + run["removed"]:
        report["evidence_pass_rate"] = run["kept"] / (run["kept"] + run["removed"])
    return report


def average(reports: list[Report]) -> Report:
    # Only what every report has: a mean over different sets would compare unlike things.
    # `regressions` reports a metric that is lost this way.
    shared = set.intersection(*(set(r) for r in reports))
    return {k: sum(r[k] for r in reports) / len(reports) for k in shared}


def regressions(before: dict[str, Report], after: dict[str, Report], rules: dict) -> list[str]:
    found = []
    means = average(list(before.values())), average(list(after.values()))
    scopes = [(name, before[name], after[name], rules["repo_drop"]) for name in before]
    for name, old, new, drop in [*scopes, ("mean", *means, rules["mean_drop"])]:
        # Rounding error of a mean must not decide at the exact limit.
        found += [f"{name}: {k} fell from {old[k]:.2f} to {new[k]:.2f}" for k in QUALITY
                  if k in old and k in new and old[k] - new[k] > drop + 1e-9]
        if name != "mean":
            found += [f"{name}: {k} rose from {old[k]:g} to {new[k]:g}" for k in COUNTS
                      if k in old and k in new and new[k] > old[k]]
    old, new = means
    # Losing a number must not pass as an unchanged one.
    found += [f"mean: {k} was measured before but not in every run after" for k in QUALITY + COUNTS + RUN_COSTS
              if k in old and k not in new]
    if "repair_rate" in old and "repair_rate" in new and new["repair_rate"] - old["repair_rate"] > rules["repair_rate_rise"] + 1e-9:
        found.append(f"mean: repair_rate rose from {old['repair_rate']:.2f} to {new['repair_rate']:.2f}")
    if "credits_per_call" in old and "credits_per_call" in new and new["credits_per_call"] > old["credits_per_call"] * (1 + rules["cost_rise"]) + 1e-9:
        found.append(f"mean: credits_per_call rose from {old['credits_per_call']:.1f} to {new['credits_per_call']:.1f}")
    return found


def table(before: dict[str, Report], after: dict[str, Report]) -> list[str]:
    rows = ["| repository | metric | before | after | change |", "| --- | --- | --- | --- | --- |"]
    scopes = [*((n, before[n], after[n]) for n in before),
              ("mean", average(list(before.values())), average(list(after.values())))]
    for name, old, new in scopes:
        for k in QUALITY + COUNTS + RUN_COSTS:
            if k in old and k in new:
                rows.append(f"| {name} | {k} | {old[k]:.2f} | {new[k]:.2f} | {new[k] - old[k]:+.2f} |")
    return rows


def read_side(dirs: list[Path], goldens: dict[str, dict], source: Path | None) -> tuple[dict[str, Report], set[str], list[str]]:
    reports, labels, errors = {}, set(), []
    for name, golden in goldens.items():
        runs = []
        for folder in dirs:
            path = folder / f"{name}.json"
            try:
                result = load(path)
                runs.append(measure(golden, result, source / name if source else None))
                run = result.get("run", {})
                labels.update([run["model"], *run["versions"]] if run else ["unknown (no run block)"])
            except FileNotFoundError:
                # The measurement stops when a reply stays invalid after its repair.
                errors.append(f"{path}: no result; the run failed or was not made")
            except ERRORS as exc:
                errors.append(f"{path}: invalid result: {exc}")
        if runs:
            reports[name] = average(runs)
    return reports, labels, errors


def self_test(goldens: dict[str, dict], rules: dict) -> None:
    def perfect(golden: dict) -> dict:
        return {
            "commit": golden["commit"],
            "features": [{"name": f["name"], "evidence": f["evidence"]} for f in golden["features"]],
            "technologies": [{"name": t["name"], "evidence": t["evidence"]} for t in golden["technologies"]],
            "run": {"model": "m", "versions": ["p-v1"], "calls": 10, "repairs": 1, "micro_credits": 100_000_000,
                    "unknown_charges": 0, "kept": 9, "removed": 1, "omitted_files": 0, "unsummarized": 0},
        }

    base = {name: perfect(golden) for name, golden in goldens.items()}
    first = next(iter(goldens))

    def compare(results: dict[str, dict]) -> list[str]:
        sides = [{n: measure(goldens[n], r[n], None) for n in goldens} for r in (base, results)]
        assert len(table(*sides)) > 2
        return regressions(*sides, rules)

    def changed(edit) -> dict[str, dict]:
        results = copy.deepcopy(base)
        for name, result in results.items():
            edit(name, result)
        return results

    assert compare(base) == []

    def half(_: str, r: dict) -> None:
        r["features"] = r["features"][: len(r["features"]) // 2]

    def one_empty(name: str, r: dict) -> None:
        if name == first:
            r["technologies"] = []

    def banned(name: str, r: dict) -> None:
        if name == first:
            r["technologies"].append({"name": goldens[name]["forbidden_technologies"][0]["names"][0], "evidence": ["x:1"]})

    for edit, expected in (
        (half, "mean: feature_recall"),
        (one_empty, f"{first}: technology_recall"),
        (banned, f"{first}: forbidden_technologies"),
        (lambda _, r: r["run"].update(repairs=9), "mean: repair_rate"),
        (lambda _, r: r["run"].update(micro_credits=200_000_000), "mean: credits_per_call"),
        (lambda _, r: r["run"].update(removed=9), "mean: evidence_pass_rate"),
    ):
        assert any(line.startswith(expected) for line in compare(changed(edit))), expected
    # Lower cost and older results without a run block are not regressions.
    assert compare(changed(lambda _, r: r["run"].update(micro_credits=1))) == []
    old_format = {n: measure(goldens[n], {k: v for k, v in base[n].items() if k != "run"}, None) for n in goldens}
    assert regressions(old_format, {n: measure(goldens[n], base[n], None) for n in goldens}, rules) == []
    # The other way round the numbers are lost, also when only one repository lacks them.
    for edit in (lambda _, r: r.pop("run"), lambda name, r: r.pop("run") if name == first else None):
        lost = [line for line in compare(changed(edit)) if "not in every run after" in line]
        assert len(lost) == 3, lost

    code = "def login(user):\n    return check(user)"
    for edit in (
        lambda r: r.update(excerpt=code),
        lambda r: r["features"][0].update(code=code),
        lambda r: r["features"][0].update(name=code),
        lambda r: r["features"][0].update(evidence=["app.py:1#if (a) { b(); }"]),
        lambda r: r["run"].update(prompt=code),
        lambda r: r["run"].update(versions=[code]),
        lambda r: r["run"].update(calls=code),
    ):
        result = copy.deepcopy(base[first])
        edit(result)
        try:
            measure(goldens[first], result, None)
        except ValueError:
            continue
        raise AssertionError("code was accepted")

    with tempfile.TemporaryDirectory() as tmp:
        runs = [Path(tmp) / "a", Path(tmp) / "b"]
        for folder, results in zip(runs, (base, changed(half))):
            folder.mkdir()
            for name, result in results.items():
                (folder / f"{name}.json").write_text(dumps(result), encoding="utf-8")
        reports, labels, errors = read_side(runs, goldens, None)
        assert not errors and labels == {"m", "p-v1"} and 0.5 < reports[first]["feature_recall"] < 1
        (runs[1] / f"{first}.json").unlink()
        assert len(read_side(runs, goldens, None)[2]) == 1
    print("self-test passed")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--before", type=Path, nargs="+", help="result directories, one per run")
    parser.add_argument("--after", type=Path, nargs="+", help="result directories, one per run")
    parser.add_argument("--source", type=Path, help="directory of <golden name>/ checkouts")
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    rules = load(GOLDEN / "thresholds.json")["regression"]
    goldens = {p.stem: load(p) for p in sorted(GOLDEN.glob("*.json")) if p.stem != "thresholds"}
    # The measurement never sends the synthetic case, so it has no result.
    goldens = {name: golden for name, golden in goldens.items() if not golden.get("local")}
    if args.self_test:
        self_test(goldens, rules)
        return 0
    if not (args.before and args.after and args.source):
        parser.error("give --self-test, or --before, --after and --source")

    errors = [e for n, g in goldens.items() if (e := checkout_error(g["commit"], args.source / n))]
    before, old_labels, old_errors = read_side(args.before, goldens, args.source)
    after, new_labels, new_errors = read_side(args.after, goldens, args.source)
    errors += old_errors + new_errors
    if errors:
        print("\n".join(errors))
        return 1
    print(f"before ({len(args.before)} runs): {', '.join(sorted(old_labels))}")
    print(f"after ({len(args.after)} runs): {', '.join(sorted(new_labels))}")
    print("\n".join(table(before, after)))
    skipped = sorted(average(list(after.values())).keys() - average(list(before.values())).keys())
    if skipped:
        print(f"not compared, missing before: {', '.join(skipped)}")
    found = regressions(before, after, rules)
    print("\n".join(f"REGRESSION {line}" for line in found) if found else "no regression")
    return int(bool(found))


if __name__ == "__main__":
    sys.exit(main())
