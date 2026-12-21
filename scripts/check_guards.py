#!/usr/bin/env python3
"""Match v0.11 field/outcome pairs and independently reconcile both CLI surveys."""
import argparse
import csv
import subprocess
import tempfile
from collections import Counter, defaultdict
from pathlib import Path

from check_mutable import EVIDENCE, FLAGS, analyzed, skipped
from survey_upstream import REV, URL, inventory, require, run

LABELS = ("preserved", "mentioned", "conditional", "unmentioned")
REFS = {"mentioned", "preserved", "selector", "equality"}


def evidence(repo, baseline, current, shared_deps=None):
    """Use the exact same source map with both versions of the Rust library."""
    with tempfile.TemporaryDirectory() as tmp:
        exe = Path(tmp).resolve() / "compare-fields"
        cmd = ["rustc", "--edition=2021", "-O", str(Path(__file__).with_name("compare_fields.rs")),
               "-o", str(exe)]
        if shared_deps:
            cmd.extend(["-L", f"dependency={shared_deps}"])
        for name, release in (("baseline", baseline), ("rattle_cover", current)):
            cmd.extend(["-L", f"dependency={release}/deps",
                        "--extern", f"{name}={release}/librattle_cover.rlib"])
        subprocess.run(cmd, check=True)
        result = subprocess.check_output([exe, REV], cwd=repo, text=True)
        return result.splitlines()


def compare(lines, before, after, *, initial=468038, allow_changes=None):
    a, b = analyzed(before), analyzed(after)
    require(len(a) == 62192 and before["counts"]["unknown"] == initial, "Wrong baseline")
    require(a.keys() == b.keys() and skipped(before) == skipped(after), "Inventory changed")
    counts = [defaultdict(Counter), defaultdict(Counter)]
    rows, changes = defaultdict(Counter), Counter()
    for line in lines:
        path, name, number, old, new, state, amount = line.split("\t")
        key = (path, name, int(number))
        n = int(amount)
        require(key in a and n > 0 and state in ("true", "false"), line)
        for totals, label in zip(counts, (old, new)):
            kind = "referenced" if label in REFS else label
            require(kind in EVIDENCE, line)
            totals[key][kind] += n
            if state == "true":
                totals[key]["state_pairs"] += n
                if label in REFS:
                    totals[key]["state_referenced"] += n
        if old == "unknown":
            require(new in (*LABELS, "unknown"), line)
            rows[key]["original"] += n
            rows[key][new] += n
            if state == "true" and new != "unknown":
                rows[key]["state"] += n
        elif old != new:
            changes[old, new] += n
            if new == "unknown":
                rows[key]["new_unknown"] += n
    for key in a:
        require(a[key]["postcondition"] == b[key]["postcondition"], key)
        for totals, survey in zip(counts, (a, b)):
            for field in (*EVIDENCE, "state_pairs", "state_referenced"):
                require(totals[key][field] == survey[key][field], (key, field))
    if allow_changes is None:
        require(not any(old in ("preserved", "selector", "conditional", "equality")
                        for old, _ in changes), "Prior equality, selector or guard changed")
    else:
        require(changes.keys() <= allow_changes, f"Unexpected transitions: {changes.keys() - allow_changes}")
    return rows, changes


def stages(repo, baseline, intermediate, current, *, versions, initial, allowed):
    """Compare two builds against the same baseline and independent CLI reports."""
    files, links = inventory(repo)

    def survey(directory, version):
        binary = (directory / "rattle-cover").resolve()
        actual = subprocess.check_output([binary, "--version"], text=True).strip()
        require(actual == f"rattle-cover {version}", f"Wrong binary at {binary}")
        return run(repo, binary, FLAGS + ["--signatures"], files, links)

    before = survey(baseline, versions[0])

    def match(directory, after):
        lines = evidence(repo, baseline, directory, current / "deps")
        return compare(lines, before, after, initial=initial, allow_changes=allowed)

    control, earlier = match(intermediate, survey(intermediate, versions[1]))
    after = survey(current, versions[1])
    rows, changes = match(current, after)
    require(rows.keys() == control.keys(), "Baseline functions changed")
    return rows, changes, before, after, control, earlier


def write_csv(dest, rows, baseline_column="unknown_v011"):
    columns = ("original", *LABELS, "unknown", "new_unknown", "state")
    with dest.open("w", newline="", encoding="utf-8") as out:
        writer = csv.writer(out)
        writer.writerow(["path", "name", "line", baseline_column, *LABELS,
                         "still_unknown", "new_unknown", "resolved_state", "source"])
        for key in sorted(rows):
            file, _, line = key
            writer.writerow([*key, *(rows[key][k] for k in columns),
                             f"{URL}/blob/{REV}/{file}#L{line}"])


def render(rows, changes, before, after):
    areas = defaultdict(Counter)
    total = Counter()
    for (path, _, _), row in rows.items():
        areas[path.split("/")[1]].update(row)
        total.update(row)
    initial = total["original"]
    recovered = initial - total["unknown"]
    improved = sum(row["original"] > row["unknown"] for row in rows.values())
    cleared = sum(row["original"] > 0 and not row["unknown"] and not row["new_unknown"]
                  for row in rows.values())
    a, b = before["counts"], after["counts"]
    require(total["unknown"] + total["new_unknown"] == b["unknown"], "Unknown totals differ")
    lines = [f"""# Parameterized modules and guarded predicates in v0.12

**{recovered:,} of {initial:,} original unknowns ({recovered/initial:.1%})** gained a classification across {improved:,} functions. {cleared:,} functions that had unknowns now have none. Of the resolved pairs, {total['state']:,} concern mutable state or IO and {recovered-total['state']:,} concern results.

| v0.12 label for a v0.11 unknown | Pairs | What the scanner found |
| --- | ---: | --- |
| Preserved | {total['preserved']:,} | Explicit preservation on this outcome |
| Mentioned | {total['mentioned']:,} | A field reference without a preservation claim |
| Conditional | {total['conditional']:,} | A reference in the conclusion of a supported implication |
| Unmentioned | {total['unmentioned']:,} | No reference detected after resolving the supported predicates |
| Still unknown | {total['unknown']:,} | Insufficient evidence |

A conditional reference can depend on a test of the final state. Inspect the guard before relying on it. Unmentioned fields may be intentional. One large record can contribute hundreds of pairs.

## Where the original unknowns went

| Under `rattle/` | Original | Preserved | Mentioned | Conditional | Unmentioned | Still unknown |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |"""]
    for area, row in sorted(areas.items(), key=lambda item: (-item[1]["original"], item[0])):
        cells = " | ".join(f"{row[k]:,}" for k in ("original", *LABELS, "unknown"))
        lines.append(f"| {area} | {cells} |")
    lines.append(f"""
## Other changes

{total['new_unknown']:,} previously classified pairs became unknown. The repository now has **{b['unknown']:,} unknown pairs**. Functions with only unknown evidence fell from {a['unknown_only']:,} to {b['unknown_only']:,}.

| Earlier label | New label | Pairs outside the original unknowns |
| --- | --- | ---: |""")
    for (old, new), n in sorted(changes.items()):
        lines.append(f"| {old} | {new} | {n:,} |")
    path = "rattle/compiler/backend/codegen"
    lines.append(f"""
## Reading the evidence

- [`KeepsValues`]({URL}/blob/{REV}/{path}/quick/specs/Internal/Code/Sized.antt#L166-L178) inherits four module arguments. The call to `StillFits` reuses those arguments. The final values and owners have explicit old-state equalities.
- [`Stays`]({URL}/blob/{REV}/{path}/optimizing/passes/simplify/specs/Bounds/Lent.antt#L38-L39) preserves roles and analyses directly. The size requirements for the final scratch space depend on `ScratchSized` holding on entry. The guard stays visible in the field report.
- Missing or ambiguous imports, hidden higher-order uses, complex binders and disjunctions can still prevent a classification. This is a syntactic review. No proofs were run.

## Validation

Both versions surveyed [the same upstream revision]({URL}/tree/{REV}) with `--bazel --specs`. Both selected {after['regular_files']:,} regular sources and reported the same two [negative syntax fixtures](repository-coverage.md#source-inventory). The comparison matches paths, declaration names and lines, outcome conditions and lines, and field paths across all {b['field_outcomes']:,} pairs. It checks the transitions against independent CLI surveys for {b['analyzed']:,} analyzed declarations and verifies the same {b['skipped']:,} skips.

[Reproduce the comparison and export CSV](validation.md#guarded-predicate-comparison) · [Resolution rules](analysis.md#parameterized-modules-and-guards)
""")
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("repo", type=Path)
    parser.add_argument("--baseline", type=Path, default=Path("target/v11/release"))
    parser.add_argument("--current", type=Path, default=Path("target/release"))
    parser.add_argument("--report", type=Path)
    parser.add_argument("--csv", type=Path)
    args = parser.parse_args()
    files, links = inventory(args.repo)
    reports = []
    for directory, version in ((args.baseline, "0.11.0"), (args.current, "0.12.0")):
        binary = (directory / "rattle-cover").resolve()
        actual = subprocess.check_output([binary, "--version"], text=True).strip()
        require(actual == f"rattle-cover {version}", f"Wrong binary at {binary}")
        reports.append(run(args.repo, binary, FLAGS + ["--signatures"], files, links))
    rows, changes = compare(evidence(args.repo, args.baseline, args.current), *reports)
    report = render(rows, changes, *reports)
    if args.report:
        args.report.write_text(report, encoding="utf-8")
    if args.csv:
        write_csv(args.csv, rows)
    print(report, end="")


if __name__ == "__main__":
    main()
