#!/usr/bin/env python3
"""Trace v0.12 unknowns through public re-exports and higher-order predicates."""
import argparse
import subprocess
from collections import Counter
from pathlib import Path

from check_guards import FLAGS, compare, evidence, write_csv
from survey_upstream import REV, URL, inventory, require, run

ALLOWED = {
    ("conditional", "preserved"), ("conditional", "mentioned"),
    ("mentioned", "preserved"), ("mentioned", "conditional"),
}


def measure(repo, baseline, exports, current):
    files, links = inventory(repo)

    def survey(directory, version):
        binary = (directory / "rattle-cover").resolve()
        actual = subprocess.check_output([binary, "--version"], text=True).strip()
        require(actual == f"rattle-cover {version}", f"Wrong binary at {binary}")
        return run(repo, binary, FLAGS + ["--signatures"], files, links)

    before = survey(baseline, "0.12.0")

    def match(directory, after):
        lines = evidence(repo, baseline, directory, current / "deps")
        return compare(lines, before, after, initial=394654, allow_changes=ALLOWED)

    control, _ = match(exports, survey(exports, "0.13.0"))
    checkpoint = sum(row["original"] - row["unknown"] for row in control.values())
    require(checkpoint == 59550, "Wrong public re-export checkpoint")
    after = survey(current, "0.13.0")
    rows, changes = match(current, after)
    require(rows.keys() == control.keys(), "Baseline functions changed")
    return rows, changes, before, after, checkpoint


def render(rows, changes, before, after, checkpoint):
    total = Counter()
    for row in rows.values():
        total.update(row)
    initial = total["original"]
    recovered = initial - total["unknown"]
    require(recovered > checkpoint, "Check that the final build includes the callback resolver")
    improved = sum(row["unknown"] < row["original"] for row in rows.values())
    cleared = sum(not row["unknown"] for row in rows.values())
    counts = after["counts"]
    require(initial == before["counts"]["unknown"], "Baseline unknowns differ")
    require(total["unknown"] == counts["unknown"] and not total["new_unknown"],
            "Check unexpected new unknowns")
    tree = f"{URL}/blob/{REV}/rattle/compiler"
    simplify = f"{tree}/backend/codegen/optimizing/passes/simplify"
    terms = f"{tree}/backend/passes/quick-specialize"
    lines = [f"""# Higher-order predicates and lambdas in v0.13

**{recovered:,} of {initial:,} v0.12 unknown pairs ({recovered/initial:.1%})** gained a classification across {improved:,} functions. {cleared:,} functions have no unknowns left. Of the newly classified pairs, {total['state']:,} concern mutable state or IO and {recovered-total['state']:,} concern results.

| v0.13 evidence | Original unknowns | Meaning |
| --- | ---: | --- |
| Preserved | {total['preserved']:,} | Explicit equality with the corresponding old state |
| Mentioned | {total['mentioned']:,} | A field reference without a preservation claim |
| Conditional | {total['conditional']:,} | A reference under a premise or a constructor case |
| Unmentioned | {total['unmentioned']:,} | No reference detected after expansion |
| Still unknown | **{total['unknown']:,}** | Insufficient evidence |

An unmentioned field is a review candidate. It can be intentional. A single large state record can contribute hundreds of pairs. No Rattle proofs were run.

## What made the difference

The intermediate build with only public re-export resolution classified **{checkpoint:,}** of the same original unknowns. The complete build classified **{recovered-checkpoint:,} more** on net. That increment includes callback binding, library lookup, guard handling and changes to the expansion limits. The two stages can interact.

- [`bin`]({simplify}/src/walk/arith.rt#L122-L126) passes a partial predicate to `Valued`. A [public import]({simplify}/specs/Walk/Told.antt#L35-L40) leads to the [record definition]({simplify}/specs/Walk/Told/Steps.antt#L266-L274).
- [`known_value`]({terms}/src/terms/evaluate.rt#L214-L220) supplies two arguments to [`MatchOption`]({tree}/lemmas/src/Options.antt#L52-L55). The equality between the final and initial terms applies only when the result is `none`.
- [`find_tables`]({tree}/backend/codegen/baseline/src/prologue.rt#L203-L205) passes facts to [`OnOk`]({tree}/lemmas/src/Results.antt#L48-L61). The resolver follows the lambda through `IfOk` and records the `Ok` condition.

## Previously classified pairs

No classified pair became unknown. These changes are outside the {initial:,} original unknowns.

| Earlier label | New label | Pairs |
| --- | --- | ---: |"""]
    for (old, new), n in sorted(changes.items()):
        lines.append(f"| {old} | {new} | {n:,} |")
    lines.append(f"""
The two mentions that became conditional concern `terms.new.nodes` in [`field`]({terms}/src/terms/fields.rt#L327-L337) and [`reached`]({terms}/src/decode/values.rt#L368-L378). [`IsTermIfFound`]({terms}/specs/Internal/Terms/Steps.antt#L255-L256) passes the length comparison as a proposition. [`IfFound`]({terms}/specs/Internal/Terms/Steps.antt#L124-L125) requires it only when the result differs from `no_index`.

## Validation and limits

The three builds use [the same Rattle revision]({URL}/tree/{REV}) with `--bazel --specs`. The comparison matches every field path and outcome on {counts['field_outcomes']:,} pairs, reconciles each function with independent CLI surveys and checks that existing guards survive where the label stays conditional. All builds analyzed {counts['analyzed']:,} declarations, skipped {counts['skipped']:,} and reported the same two [malformed syntax fixtures](repository-coverage.md#source-inventory).

Opaque calls, unsupported binders, pattern matches outside the recognized cases and untracked payloads can leave fields unknown. Check the displayed premise before relying on a conditional reference.

[Reproduce the comparison and export CSV](validation.md#callback-comparison) · [Resolution rules](analysis.md#higher-order-predicates-and-lambdas)
""")
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("repo", type=Path)
    parser.add_argument("--baseline", type=Path, default=Path("target/v12-src/release"))
    parser.add_argument("--exports", type=Path, default=Path("target/export-control/release"))
    parser.add_argument("--current", type=Path, default=Path("target/bench/release"))
    parser.add_argument("--report", type=Path)
    parser.add_argument("--csv", type=Path)
    args = parser.parse_args()
    result = measure(args.repo, args.baseline, args.exports, args.current)
    report = render(*result)
    if args.report:
        args.report.write_text(report, encoding="utf-8")
    if args.csv:
        write_csv(args.csv, result[0], "unknown_v012")
    print(report, end="")


if __name__ == "__main__":
    main()
