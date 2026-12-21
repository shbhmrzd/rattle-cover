#!/usr/bin/env python3
"""Measure the exact v0.9 mutable skips on the same pinned inputs."""
import argparse
import csv
import re
import subprocess
from collections import Counter
from pathlib import Path

from survey_upstream import REV, URL, inventory, require, run

REASON = "unsupported mutable type or model"
FLAGS = ["--bazel", "--specs"]
EVIDENCE = ["referenced", "conditional", "unmentioned", "unknown"]
COLUMNS = ["postcondition", "state_pairs", "state_referenced", *EVIDENCE]


def skipped(report):
    rows = {}
    for path, file in report["files"].items():
        for text in file.get("skipped", []):
            m = re.fullmatch(r"(.+) at line (\d+): (.+)", text)
            require(m, f"Invalid skipped declaration {path} {text}")
            key = (path, m[1], int(m[2]))
            require(key not in rows, f"Duplicate skip {key}")
            rows[key] = m[3]
    return rows


def analyzed(report):
    rows = {}
    for path, file in report["files"].items():
        signatures = file.get("signatures", [])
        require(len(signatures) == file["counts"]["analyzed"], path)
        for field in EVIDENCE:
            require(sum(s[field] for s in signatures) == file["counts"][field], path)
        for s in signatures:
            key = (path, s["name"], s["line"])
            require(key not in rows, f"Duplicate declaration {key}")
            require(s["state_referenced"] <= min(s["state_pairs"], s["referenced"]), key)
            rows[key] = s
    return rows


def compare(before, after):
    original = skipped(before)
    cohort = {k for k, reason in original.items() if reason == REASON}
    require(len(cohort) == 10541 and before["counts"]["analyzed"] == 45198,
            "Expected the v0.9 baseline for all inputs")
    current, remaining = analyzed(after), skipped(after)
    require(current.keys().isdisjoint(remaining), "Overlapping signature outcomes")
    require(cohort <= current.keys() | remaining.keys(), "Missing original declarations")
    return ({k: current[k] for k in cohort & current.keys()},
            {k: remaining[k] for k in cohort & remaining.keys()})


def write_csv(path, recovered, remaining):
    with path.open("w", newline="", encoding="utf-8") as out:
        writer = csv.writer(out)
        writer.writerow(["path", "name", "line", "status", "reason", *COLUMNS, "source"])
        for key in sorted(recovered.keys() | remaining.keys()):
            file, _, line = key
            sig = recovered.get(key, {})
            writer.writerow([*key, "analyzed" if sig else "skipped", remaining.get(key, ""),
                             *(sig.get(k, "") for k in COLUMNS), f"{URL}/blob/{REV}/{file}#L{line}"])


def render(before, after, recovered, remaining):
    count = len(recovered)
    total = count + len(remaining)
    stats = after["counts"]
    seen = stats["analyzed"] + stats["skipped"]
    values = recovered.values()
    post = sum(s["postcondition"] for s in values)
    state = sum(s["state_pairs"] > 0 for s in values)
    refs = sum(s["state_referenced"] > 0 for s in values)
    unknown = sum(s["unknown"] == sum(s[k] for k in EVIDENCE) for s in values)
    gaps = sum(s["unmentioned"] for s in values)
    unspecified = sum(s["unmentioned"] for s in values if not s["postcondition"])
    pool = Counter(k[0].split("/")[1] for k in recovered.keys() | remaining.keys())
    by_area = Counter(k[0].split("/")[1] for k in recovered)
    reasons = Counter(remaining.values())
    lines = [f"""# Mutable state coverage in v0.10

**{count:,} of {total:,} original skips ({count/total:.1%})** now produce an analysis. {len(remaining):,} remain skipped.
Both versions surveyed the same [Rattle commit]({URL}/tree/{REV}) with `--bazel --specs`.
All {after['regular_files']:,} regular sources were selected. The same two [negative syntax tests](repository-coverage.md#source-inventory) failed in both runs.

Each original skip with the exact reason `{REASON}` must match one analyzed or skipped declaration by source path, qualified function name and line.
The check rejects missing and duplicate matches. Changing the skip reason earns no credit.

## Original skips by area

| Under `rattle/` | v0.9 skips | Now analyzed | Still skipped |
| --- | ---: | ---: | ---: |"""]
    for area, n in sorted(pool.items(), key=lambda pair: (-pair[1], pair[0])):
        lines.append(f"| {area} | {n:,} | {by_area[area]:,} | {n-by_area[area]:,} |")
    lines.append(f"""
## What the extra analysis tells us

- {state:,} recovered functions have at least one tracked final-state or IO field. The remaining function yields only return evidence. In [`Condvar::word`]({URL}/blob/{REV}/rattle/library/third_party/rust/std/src/sync/mutex/condvar.rt#L74) the receiver contains an atomic with a unit model. The returned loan still has two endpoints.
- {post:,} have a recognized postcondition. {refs:,} have at least one nonconditional state or IO reference. A selector, mention, equality or preservation counts as a reference.
- {unknown:,} yield only unknown evidence. The other {count-unknown:,} have at least one classified pair, including unmentioned pairs.
- {unspecified:,} of the {gaps:,} unmentioned pairs come from functions without a recognized postcondition. Large nested records can create hundreds of pairs in one declaration. These are syntactic observations and do not establish defects.

[`Parts::part_for`]({URL}/blob/{REV}/rattle/compiler/backend/build/objects/src/kept/parts.rt#L229-L238) demonstrates the benefit.
Its receiver contains hash maps. Tracking them as whole values lets the scanner distinguish the preservation of `self.new.made` from the promise about `result.group`.
The [`joined_keys` example]({URL}/blob/{REV}/rattle/compiler/backend/codegen/optimizing/passes/simplify/tests/shapes/src/cases.rt#L20) from v0.9 can now be analyzed too. It has no written postcondition, so this one declaration adds 1,079 unmentioned pairs.

## Remaining reasons

| Current reason for an original skip | Count |
| --- | ---: |""")
    for reason, n in sorted(reasons.items(), key=lambda pair: (-pair[1], pair[0])):
        lines.append(f"| {reason} | {n:,} |")
    lines.append(f"""
For example, [`Names`]({URL}/blob/{REV}/rattle/compiler/driver/tests/programs/samples/calculator/library/src/parse.rt#L5-L10) depends on a map imported without a resolvable build edge.
[`reach`]({URL}/blob/{REV}/rattle/compiler/resolve/src/update/dependents.rt#L68-L73) takes an optional mutable reference.
[`borrowed`]({URL}/blob/{REV}/rattle/library/core/tests/pointer_moves/non_null/src/lib.rt#L18-L24) needs a raw memory contract.

## Whole repository

| Measure | v0.9 | v0.10 |
| --- | ---: | ---: |""")
    for label, field in [("Named function patterns", "named_fn_tokens"), ("Outside scan", "outside_scope"),
                         ("Analyzed", "analyzed"), ("Skipped", "skipped"),
                         ("With a postcondition", "with_postcondition"), ("Only unknowns", "unknown_only"),
                         ("Field/outcome pairs", "field_outcomes"), ("Unknown pairs", "unknown")]:
        lines.append(f"| {label} | {before['counts'][field]:,} | {stats[field]:,} |")
    lines.append(f"""
The scanner analyzes {stats['analyzed']:,} of {seen:,} encountered signatures ({stats['analyzed']/seen:.1%}) and {stats['analyzed']/stats['named_fn_tokens']:.1%} of named `fn` patterns.
The latter is a lexical estimate that can include macros and invalid code.
The repository-wide count for `{REASON}` is {after['skip_reasons'][REASON]:,}.
Only {reasons[REASON]:,} of those belong to the original group. Newly reached declarations and changes in the first failing check can add new skips.

[Reproduce the comparison and export all rows](validation.md#mutable-state-comparison) · [Resolution rules](analysis.md#mutable-state-resolution)
""")
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("repo", type=Path)
    parser.add_argument("--baseline", type=Path, required=True)
    parser.add_argument("--binary", type=Path, default=Path("target/release/rattle-cover"))
    parser.add_argument("--report", type=Path)
    parser.add_argument("--csv", type=Path)
    args = parser.parse_args()
    version = subprocess.check_output([args.baseline.resolve(), "--version"], text=True)
    require(version.strip() == "rattle-cover 0.9.0", "Use the v0.9.0 binary as the baseline")
    files, links = inventory(args.repo)
    before = run(args.repo, args.baseline.resolve(), FLAGS, files, links)
    after = run(args.repo, args.binary.resolve(), FLAGS + ["--signatures"], files, links)
    recovered, remaining = compare(before, after)
    parts = ("rattle/compiler/backend/build/objects/src/kept/parts.rt", "Parts::part_for", 229)
    shapes = "rattle/compiler/backend/codegen/optimizing/passes/simplify/tests/shapes/src/cases.rt"
    joined = recovered[(shapes, "joined_keys", 20)]
    word = ("rattle/library/third_party/rust/std/src/sync/mutex/condvar.rt", "Condvar::word", 74)
    require(recovered[parts]["state_referenced"] == 2, parts)
    require(not joined["postcondition"] and joined["unmentioned"] == 1079, shapes)
    require([k for k, s in recovered.items() if not s["state_pairs"]] == [word], word)
    report = render(before, after, recovered, remaining)
    if args.csv:
        write_csv(args.csv, recovered, remaining)
    if args.report:
        args.report.write_text(report, encoding="utf-8")
    else:
        print(report, end="")


if __name__ == "__main__":
    main()
