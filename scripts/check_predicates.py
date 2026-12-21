#!/usr/bin/env python3
"""Account for the v0.10 unknown pairs on identical committed Rattle sources."""
import argparse
import csv
import subprocess
from collections import Counter, defaultdict
from pathlib import Path

from check_mutable import FLAGS, analyzed, skipped
from survey_upstream import REV, URL, inventory, require, run

LABELS = ("preserved", "mentioned", "unmentioned")


def compare(before, after):
    old, new = analyzed(before), analyzed(after)
    require(before["counts"]["unknown"] == 610067 and len(old) == 62192,
            "Expected the complete v0.10 survey")
    require(old.keys() == new.keys() and skipped(before) == skipped(after),
            "Analyzed or skipped declarations changed")
    rows = {}
    for key, a in old.items():
        b = new[key]
        delta = Counter(b.get("resolved_unknowns", {}))
        require(delta.keys() <= set(LABELS) and all(n > 0 for n in delta.values()), key)
        for field in ("state_pairs", "conditional", "postcondition"):
            require(a[field] == b[field], (key, field))
        refs = delta["mentioned"] + delta["preserved"]
        require(a["referenced"] + refs == b["referenced"], key)
        require(0 <= b["state_referenced"] - a["state_referenced"] <= refs, key)
        require(a["unmentioned"] + delta["unmentioned"] == b["unmentioned"], key)
        require(a["unknown"] == b["unknown"] + sum(delta.values()), key)
        if a["unknown"]:
            rows[key] = dict(before=a["unknown"], after=b["unknown"],
                             **{k: delta[k] for k in LABELS})
    return rows


def write_csv(path, rows):
    with path.open("w", newline="", encoding="utf-8") as out:
        writer = csv.writer(out)
        writer.writerow(["path", "name", "line", "unknown_v010", *LABELS, "unknown_v011", "source"])
        for key in sorted(rows):
            file, _, line = key
            row = rows[key]
            writer.writerow([*key, row["before"], *(row[k] for k in LABELS), row["after"],
                             f"{URL}/blob/{REV}/{file}#L{line}"])


def render(before, after, rows):
    a, b = before["counts"], after["counts"]
    areas = defaultdict(Counter)
    total = Counter()
    for (file, _, _), row in rows.items():
        areas[file.split("/")[1]].update(row)
        total.update(row)
    resolved = a["unknown"] - b["unknown"]
    changed = sum(r["before"] != r["after"] for r in rows.values())
    cleared = sum(r["after"] == 0 for r in rows.values())
    state = a["unknown_state"] - b["unknown_state"]
    lines = [f"""# Whole-record predicate coverage in v0.11

**{resolved:,} of {a['unknown']:,} unknown field/outcome pairs ({resolved/a['unknown']:.1%})** received a more specific label.
{b['unknown']:,} remain unknown. Of the reclassified pairs, {state:,} concern mutable state or IO and {resolved-state:,} concern results.

Both binaries used `--bazel --specs` on the same [Rattle commit]({URL}/tree/{REV}). The comparison matches each declaration by path, qualified name and line. It checks the reported transitions against the change in each function’s evidence counts. Only existing unknowns can change.

| New label | Pairs | Interpretation |
| --- | ---: | --- |
| Preserved | {total['preserved']:,} | A matching old-state equality or an unchanged field in a record update |
| Mentioned | {total['mentioned']:,} | A direct read, which can be as narrow as checking a list length |
| Unmentioned | {total['unmentioned']:,} | No reference found after following the supported predicates |
| Still unknown | {total['after']:,} | Insufficient evidence |

Of {len(rows):,} declarations with unknown pairs, {changed:,} gained at least one classification and {cleared:,} have no unknowns left. The number with **only** unknowns fell from {a['unknown_only']:,} to {b['unknown_only']:,}.
A single large record can contribute hundreds of pairs. An unmentioned field can be intentional. These counts do not measure proof success or defects.

## Original unknowns by area

| Under `rattle/` | Original | Preserved | Mentioned | Unmentioned | Remaining |
| --- | ---: | ---: | ---: | ---: | ---: |"""]
    for area, counts in sorted(areas.items(), key=lambda p: (-p[1]["before"], p[0])):
        cells = " | ".join(f"{counts[k]:,}" for k in ("before", *LABELS, "after"))
        lines.append(f"| {area} | {cells} |")
    sample = "rattle/compiler/backend/codegen/optimizing/passes/simplify"
    row = rows[(sample + "/src/steps/reshaping.rt", "hides_counters", 58)]
    lines.append(f"""
## Reading the evidence

[`hides_counters`]({URL}/blob/{REV}/{sample}/src/steps/reshaping.rt#L58-L63) promises `Stays s.old s.new`.
[The definition]({URL}/blob/{REV}/{sample}/specs/Bounds/Lent.antt#L38-L39) equates the roles and analyses to their previous values. This accounts for {row['preserved']:,} preserved paths. The size promise is guarded by an implication. {row['after']:,} pairs stay unknown.

Try [the ledger example](../examples/ledger) to see each new label. Use `analyze --specs --bazel` on a workspace to inspect paths and definition locations. Conditional outcomes, unresolved imports, implicit module arguments and opaque whole-record calls can still leave fields unknown.

## Inventory checks

Both versions selected {after['regular_files']:,} regular sources. The same two [negative syntax fixtures](repository-coverage.md#source-inventory) failed in both runs. The {b['analyzed']:,} analyzed signatures, {b['skipped']:,} skips and {b['field_outcomes']:,} field/outcome pairs are unchanged.

[Reproduce the comparison and export a CSV](validation.md#whole-record-comparison) · [Resolution rules](analysis.md#whole-record-predicates)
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
    for binary, expected in ((args.baseline, "0.10.0"), (args.binary, "0.11.0")):
        version = subprocess.check_output([binary.resolve(), "--version"], text=True)
        require(version.strip() == f"rattle-cover {expected}", f"Expected {expected} for {binary}")
    files, links = inventory(args.repo)
    flags = FLAGS + ["--signatures"]
    before = run(args.repo, args.baseline.resolve(), flags, files, links)
    after = run(args.repo, args.binary.resolve(), flags, files, links)
    rows = compare(before, after)
    report = render(before, after, rows)
    if args.report:
        args.report.write_text(report, encoding="utf-8")
    if args.csv:
        write_csv(args.csv, rows)
    print(report, end="")


if __name__ == "__main__":
    main()
