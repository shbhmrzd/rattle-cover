#!/usr/bin/env python3
"""Trace v0.13 unknowns through pattern equations and constructor payloads."""
import argparse
from collections import Counter
from pathlib import Path

from check_guards import stages, write_csv
from survey_upstream import REV, URL, require

ALLOWED = {
    ("mentioned", "preserved"), ("conditional", "preserved"), ("conditional", "mentioned"),
}


def measure(repo, baseline, patterns, current):
    rows, changes, before, after, control, earlier = stages(
        repo, baseline, patterns, current, versions=("0.13.0", "0.14.0"),
        initial=328667, allowed=ALLOWED)
    checkpoint = sum(row["conditional"] for row in control.values())
    require(not earlier and checkpoint == 19688
            and all(r["unknown"] + r["conditional"] == r["original"] for r in control.values()),
            "Unexpected pattern-only transitions")
    return rows, changes, before, after, checkpoint


def render(rows, changes, before, after, checkpoint):
    total = Counter()
    for row in rows.values():
        total.update(row)
    initial = total["original"]
    recovered = initial - total["unknown"]
    counts = after["counts"]
    require(initial == before["counts"]["unknown"] and recovered > checkpoint,
            "Check the baseline and final build")
    require(total["unknown"] == counts["unknown"] and not total["new_unknown"],
            "Unknown totals differ")
    improved = sum(row["unknown"] < row["original"] for row in rows.values())
    cleared = sum(not row["unknown"] for row in rows.values())
    positive = recovered - total["unmentioned"]
    missing = [(path, row["unmentioned"]) for (path, _, _), row in rows.items() if row["unmentioned"]]
    frequency = Counter(n for _, n in missing)
    size, occurrences = frequency.most_common(1)[0]
    scope = sum(n for path, n in missing if path.startswith("rattle/compiler/resolve/"))
    vendor = sum(n for path, n in missing if path.startswith("rattle/third_party/rust/compiler/resolve/"))
    require(scope + vendor == total["unmentioned"], "Revisit the scope findings")
    tree = f"{URL}/blob/{REV}/rattle/compiler"
    quick = f"{tree}/backend/codegen/quick"
    simplify = f"{tree}/backend/codegen/optimizing/passes/simplify"
    lines = [f"""# Pattern matching and constructor payloads in v0.14

**{recovered:,} of {initial:,} v0.13 unknown pairs ({recovered/initial:.1%})** gained a classification in {improved:,} functions. Of those, {cleared:,} functions have no unknowns left. The scanner found positive evidence for **{positive:,} pairs**. It found no reference for the remaining {total['unmentioned']:,} newly classified pairs.

| v0.14 label | Previously unknown pairs | Interpretation |
| --- | ---: | --- |
| Preserved | {total['preserved']:,} | Explicit equality with the corresponding old state |
| Mentioned | {total['mentioned']:,} | A syntactic reference without a preservation claim |
| Conditional | {total['conditional']:,} | A reference under a constructor case or premise |
| Unmentioned | {total['unmentioned']:,} | No detected reference after expanding supported predicates |
| Still unknown | **{total['unknown']:,}** | Insufficient evidence |

{total['state']:,} newly classified pairs concern mutable state or IO and {recovered-total['state']:,} concern results. One large record can account for hundreds of pairs.

## What changed

The pattern-only build classified {checkpoint:,} of the original unknowns, all conditional. The full build with record builders, selector arguments and qualified constructor payloads added **{recovered-checkpoint:,} more on net**. The two stages interact.

- [`Matched`]({simplify}/specs/Rules/Matching.antt#L149-L151) has separate equations for `Option.none` and `Option.some`. At [the call site]({simplify}/src/walk/deciding/matches.rt#L208-L211), the former preserves the walk. The latter passes the operand payload to `Valued`. A field mentioned in both arms still carries the conditions.
- [`begin`]({quick}/src/from_code/control.rt#L205-L212) passes [`both r.new s.new`]({quick}/specs/Internal/Code/Reading.antt#L73-L78) to [`Goes`]({quick}/specs/Internal/Code/Scopes.antt#L216-L218). Under `Step.Done`, the next position flows to a callback. Under `Step.Enters`, scope and position have separate bindings. The scanner finds conditional evidence for 283 of the 504 previously unknown pairs in this function.
- [`Looks`]({quick}/specs/Internal/Code/Vectors.antt#L35-L38) copies the reader with two overrides. Substituting each record member at [`sides_of`]({quick}/src/from_code/roads.rt#L119-L133) links 260 previously unknown pairs to the correct mutable input as preserved fields.

## Interpreting the missing references

These pairs come from {len(missing):,} declarations. {occurrences:,} of them contribute exactly {size:,} pairs each. {scope:,} newly unmentioned pairs occur in `compiler/resolve` and {vendor:,} in its vendored Rust copy. [`Declares` and `Continues`]({tree}/resolve/specs/Scopes.antt#L14-L31) pass a selector on the old scope into `IsOver`. The selector reaches `definitions.now.items`. A separate check mentions `type_count`. Other fields in the scope may intentionally remain unconstrained. Review the shared predicates before opening individual findings. This is syntactic coverage and no proof was run.

## Previously classified pairs

No previously classified pair became unknown. The following transitions are outside the {initial:,} original unknowns.

| Earlier label | New label | Pairs |
| --- | --- | ---: |"""]
    for (old, new), count in sorted(changes.items()):
        lines.append(f"| {old} | {new} | {count:,} |")
    lines.append(f"""
## Validation and limits

All three builds analyzed {counts['analyzed']:,} declarations, skipped {counts['skipped']:,} and reported the same two [negative syntax fixtures](repository-coverage.md#source-inventory) on [one upstream revision]({URL}/tree/{REV}). The comparison matches {counts['field_outcomes']:,} field paths and outcomes, preserves existing guards where evidence stays conditional and checks every function against independent CLI surveys using `--bazel --specs`.

Overlapping patterns, nested destructuring and opaque computations can still prevent resolution. A symbolic payload never creates a field path on the enclosing enum.

[Reproduce this comparison and export CSV](validation.md#pattern-comparison) · [Resolution rules](analysis.md#pattern-matching-and-constructor-payloads)
""")
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("repo", type=Path)
    parser.add_argument("--baseline", type=Path, default=Path("target/v13/release"))
    parser.add_argument("--patterns", type=Path, default=Path("target/pattern-control/release"))
    parser.add_argument("--current", type=Path, default=Path("target/release"))
    parser.add_argument("--report", type=Path)
    parser.add_argument("--csv", type=Path)
    args = parser.parse_args()
    result = measure(args.repo, args.baseline, args.patterns, args.current)
    report = render(*result)
    if args.report:
        args.report.write_text(report, encoding="utf-8")
    if args.csv:
        write_csv(args.csv, result[0], "unknown_v013")
    print(report, end="")


if __name__ == "__main__":
    main()
