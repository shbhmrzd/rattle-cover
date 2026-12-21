#!/usr/bin/env python3
"""Reproduce the omission review without changing the upstream checkout."""
import argparse
import csv
import re
import subprocess
import tempfile
from collections import Counter
from pathlib import Path

from survey_upstream import REV, URL, inventory, require, run

BASE = f"{URL}/blob/{REV}/"
ROOT = "rattle/compiler/resolve/"
PROPOSALS = {
    "final_length": ("Scope::inherit", "self.new.inherited", "self.new.inherited ≡ length self.new.parameters"),
    "final_literal": ("Scope::adopt", "self.new.inherited", "self.new.inherited ≡ 0"),
    "final_some": ("Scope::set_own_name", "self.new.own_name", "IsSome self.new.own_name"),
    "error_restore": ("Scope::ty_without", "self.new.goals", "IfErr result (λ _. (self.new.goals ≡ self.old.goals))"),
}
CATEGORIES = {
    **dict.fromkeys(PROPOSALS, "candidates"),
    "field_assignment": "assignments",
    "collection_edit": "collection_edits",
    "mutable_loan": "mutable_loans",
    "shared_projection": "shared_projections",
    "no_local_write": "no_local_write",
}
ORDER = list(dict.fromkeys(CATEGORIES.values()))
FOLLOW_UP = {
    "assignments": "Check branches, later calls and temporary state",
    "collection_edits": "Check method contracts, multiplicity and earlier effects",
    "mutable_loans": "Trace the callee or alias before attributing any write",
    "shared_projections": "Check reference identity and interior state only if relevant",
    "no_local_write": "No recognized write. Helper and alias effects remain open",
}


def transitions(repo, builds):
    src = Path(__file__).with_name("compare_omissions.rs").resolve()
    with tempfile.TemporaryDirectory() as temp:
        exe = Path(temp) / "compare"
        cmd = ["rustc", "--edition=2021", "-O", src, "-o", exe,
               "-L", f"dependency={builds['rattle_cover'] / 'deps'}"]
        for name, version in [("v13", "0.13.0"), ("v14", "0.14.0"), ("rattle_cover", "0.15.0")]:
            release = builds[name]
            actual = subprocess.check_output([release / "rattle-cover", "--version"], text=True)
            require(actual.strip() == f"rattle-cover {version}", f"Unexpected {name} version {actual}")
            cmd.extend(["--extern", f"{name}={release / 'librattle_cover.rlib'}"])
        subprocess.run(cmd, check=True)
        data = subprocess.check_output([exe, REV], cwd=repo, text=True)
    pairs = {}
    for row in csv.reader(data.splitlines(), delimiter="\t"):
        path, name, line, ordinal, field, status, signal, source = row
        key = (path, name, int(line), int(ordinal), field)
        require(key not in pairs, f"Duplicate transition {key}")
        signal = re.sub(r"(?<!^)(?=[A-Z])", "_", signal).lower()
        pairs[key] = (status.lower(), signal, int(source))
    require(len(pairs) == 36630, "Wrong transition set")
    return pairs


def review(report, targets):
    totals, rows = Counter(), []
    for path, file in report["files"].items():
        expected = Counter()
        for f in file.get("signatures", []):
            n = f.get("resolved_unknowns", {}).get("unmentioned", 0)
            if n:
                expected[f["name"], f["line"]] += n
        keys = set()
        for r in file.get("predicate_omissions", []):
            name, line, field = r["function"], r["declaration_line"], r["field"]
            key = path, name, line, r["outcome"], field
            require(key not in keys, f"Duplicate pair {key}")
            keys.add(key)
            expected[name, line] -= 1
            signal, status, source = r["signal"], r["status"], r.get("source_line", 0)
            category = CATEGORIES[signal]
            totals[category] += 1
            totals["total"] += 1
            require(status == ("candidate" if signal in PROPOSALS else "open"), key)
            require(bool(source) == (category in ORDER[:4]), key)
            if key not in targets:
                continue
            require(targets.pop(key) == (status, signal, source), f"CLI/library mismatch {key}")
            question = FOLLOW_UP.get(category)
            if signal in PROPOSALS:
                fn, target, clause = PROPOSALS[signal]
                require((fn, target) == (name, field) and path.startswith(ROOT), key)
                question = f"Review ensures {{ {clause} }}"
            rows.append(dict(path=path, function=name, declaration_line=line, outcome=r["outcome"],
                             outcome_line=r["line"], condition=r["condition"], field=field, status=status,
                             signal=signal, source_line=source or "", follow_up=question,
                             source=f"{BASE}{path}#L{source or line}"))
        require(all(n == 0 for n in expected.values()), f"Omission counts differ at {path}")
    require(not targets, f"{len(targets)} unmatched transitions")
    require(dict(totals) == report["predicate_omissions"], "Summary mismatch")
    require(len({r["path"] for r in rows}) == 42, "Unexpected files")
    require(len({(r["path"], r["function"], r["declaration_line"]) for r in rows}) == 257,
            "Unexpected declarations")
    counts = Counter(r["signal"] for r in rows)
    require(counts == dict.fromkeys(PROPOSALS, 1) | {
        "field_assignment": 12, "collection_edit": 12, "mutable_loan": 14,
        "shared_projection": 22531, "no_local_write": 14057}, f"Unexpected profile {counts}")
    return sorted(rows, key=lambda r: (ORDER.index(CATEGORIES[r["signal"]]), r["path"],
                                      r["declaration_line"], r["outcome"], r["field"]))


def export(path, rows):
    with path.open("w", newline="", encoding="utf-8") as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0].keys())
        writer.writeheader()
        writer.writerows(rows)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("repo", type=Path)
    for name, default in [("v13", "v13/"), ("v14", "v14/"), ("current", "")]:
        parser.add_argument("--" + name, type=Path, default=Path(f"target/{default}release"))
    for arg in ["report", "csv", "shortlist"]:
        parser.add_argument("--" + arg, type=Path)
    args = parser.parse_args()
    builds = {"v13": args.v13.resolve(), "v14": args.v14.resolve(),
              "rattle_cover": args.current.resolve()}
    targets = transitions(args.repo, builds)
    report = run(args.repo, builds["rattle_cover"] / "rattle-cover",
                 ["--bazel", "--specs", "--signatures", "--omissions"], *inventory(args.repo))
    rows = review(report, targets)
    if args.csv:
        export(args.csv, rows)
    if args.shortlist:
        export(args.shortlist, [r for r in rows if r["source_line"]])
    if args.report:
        args.report.write_text(render(rows, report), encoding="utf-8")
    print(report["predicate_omissions"])
    print(f"v0.14 cohort of {len(rows):,} pairs", dict(Counter(r["signal"] for r in rows)))


def render(rows, report):
    def link(label, path, lines):
        return f"[{label}]({BASE}{ROOT}{path}#L{lines})"

    count = Counter(CATEGORIES[r["signal"]] for r in rows)
    scope = sum(r["field"].startswith(("scope.", "self.")) for r in rows)
    applied = len(rows) - scope
    require((scope, applied) == (36608, 22), "Unexpected receiver counts")
    copies = sum(r["path"].startswith("rattle/third_party/rust/compiler/resolve/") for r in rows)
    require(copies == 2002, "Unexpected source distribution")
    all_gaps = report["predicate_omissions"]
    lines = [f"""# Reviewing the 36,630 omissions from v0.14

**Four contract questions deserve a first look.** Another 38 pairs have local effects to trace.
No defect has been established. A deliberate abstraction can omit a write even when the body clearly performs it.

This review matches the [pinned Rattle tree]({URL}/tree/{REV}) by file, function, declaration line,
outcome index and field. It selects only pairs that changed from unknown in v0.13 to unmentioned
in v0.14. The 257 declarations span 42 files. The main resolver accounts for {len(rows)-copies:,} pairs
and its third-party counterpart for {copies:,}. Both trees count independently.

## Why one omission can produce hundreds of rows

The resolver reuses {link("a small set of predicates", "specs/Scopes.antt", "14-L31")}.
`Continues` and `Declares` reach `IsOver`, which checks items and type readiness.
This leaves 143 paths per `Scope` across 256 declarations ({scope:,} pairs).
Two declarations also leave 11 paths each on `Applied` through
{link("IsApplied", "specs/Steps/Written.antt", "75-L77")} ({applied} pairs).
{link("Scope invariants", "src/scope.rt", "199-L220")} already constrain some values.
Adding a blanket equality to a shared predicate would impose the same obligations on operations with different effects.

| Strongest local observation | Pairs | Review decision |
| --- | ---: | --- |
| Explicit exit effect | {count['candidates']} | Check the four proposals below against caller needs |
| Other assignment | {count['assignments']} | Trace conditions, temporary state and subsequent calls |
| Possible collection edit | {count['collection_edits']} | Inspect the callee and prior state |
| Mutable borrow | {count['mutable_loans']} | Trace what the receiver can change |
| Shared projection without a stronger signal | {count['shared_projections']:,} | Check identity or internal state if relevant |
| Other paths without a recognized write | {count['no_local_write']:,} | Keep open for alias and helper analysis |

## Four candidate guarantees

| Assignment | Field | Clause to review |
| --- | --- | --- |"""]
    for r in rows:
        if r["status"] == "candidate":
            lines.append(f"| [`{r['function']}`]({r['source']}) | `{r['field']}` | `{r['follow_up'][7:]}` |")
    lines.append(f"""
- **Inherited parameters.** `inherit` records the final parameter count. `adopt` calls it and then resets the count to zero.
  {link("Export", "src/scope/generics/export.rt", "20-L27")} uses that distinction and
  {link("derive", "src/steps/derive.rt", "50-L52")} adopts parameters. Check the length model and checked integer conversion.
- **Presence of the impl name.** `set_own_name` constructs a name. {link("Name resolution", "src/scope/named_impl.rt", "172-L174")}
  tests its presence. The existing invariant bounds a name when present. The candidate promises presence on return.
- **Retry on failure.** {link("ty_without", "src/scope/witness.rt", "204-L227")} restores the saved goals after a failed attempt.
  {link("Associated types", "src/headers/impls/associated.rt", "50-L71")} can retry. The proposal applies only on `Err`.
  It makes no promise about goals on success.

A trial added these four clauses and the needed imports to an in-memory source map.
Five labels changed. The inherited count and the parameters it depends on became mentioned, the reset
became an equality, and the name and goals became mentioned. The scanner records the inline error
clause as a mention and does not prove rollback or even encode its guard in that label.
The trial checked every other field label and recorded condition for stability. It did not type-check
or prove the proposed clauses. No upstream files changed.

## Where to look next

The other assignments include transient flags, error recording and writes followed by further calls.
For example, {link("part_of", "src/scope/projection.rt", "96-L116")} puts back a vector that another call
can modify. Reinstalling it does not establish preservation. For
{link("push_goal", "src/scope/witness.rt", "195-L202")}, check what `cover` allows before promising append-only behavior.
A single borrow in {link("argument processing", "src/scope/path/arguments.rt", "342-L367")} reaches several leaves.
The table links the strongest observation for each remaining pair with local evidence.

| Source | Field | Observation |
| --- | --- | --- |""")
    for r in rows:
        if r["status"] == "open" and r["source_line"]:
            signal = r["signal"].replace("_", " ")
            lines.append(f"| [`{r['function']}`]({r['source']}) | `{r['field']}` | {signal} |")
    lines.append(f"""
## Scope and checks

The ordinary `survey --specs --bazel --omissions` command includes all {all_gaps['total']:,} gaps exposed
by predicate expansion on this tree, including older ones. Its {all_gaps['candidates']:,} syntactic candidates
have not all had caller review. Use [the comparison script](validation.md#omission-comparison)
to isolate the 36,630 pairs and export either the 42 local observations or every pair.

The comparison checked {report['counts']['field_outcomes']:,} field/outcome keys against v0.14.
Raw labels, conditions and existing priority decisions stayed intact. The survey retains two
expected syntax-error fixtures. Macros, aliases, whole-record replacement, helper calls and
unrecognized mutations can all escape this local scan. No group is an estimate of confirmed false positives.
""")
    return "\n".join(lines)


if __name__ == "__main__":
    main()
