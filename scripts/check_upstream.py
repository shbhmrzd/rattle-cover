"""Repeat the source-only compatibility check with a local copy of rattle/tests."""

import argparse
from copy import deepcopy
from collections import Counter
import re
import json
import shutil
import subprocess
import tempfile
from pathlib import Path

# Files are read at the initial release, never executed. The edits below
# are deliberate omissions in temporary copies of real postconditions.
CASES = [
    ("programs/assuming/numbers/src/lib.rt", "second", "result ≡ b", "result"),
    ("programs/by_hand/borrows/src/lib.rt", "clear", "target.new ≡ 0", "target.new"),
    ("programs/families/store/src/lib.rt", "replace", "result ≡ new", "result"),
    ("prover/clones/claims/src/lib.rt", "keeps_key",
     "result.memo.key ≡ cache.now.memo.key", "result.memo.key"),
]
ABSTRACT_CASES = [
    ("prover/given/packed/src/lib.rt", "twelve", "result ≡ 12", "result"),
    ("programs/impl_trait/cards/src/lib.rt", "worth", "result-Score.value result ≡ rank", "result"),
    ("programs/by_hand/clauses/src/lib.rt", "quiet", "result ≡ n", "result"),
    ("programs/by_hand/clauses/src/lib.rt", "greet", "length io.new ≡ 1", "io.new"),
]


def signature_sets(scan, root):
    functions, skipped = {}, {}
    for file in scan["files"]:
        path = Path(file["path"]).relative_to(root).as_posix()
        for fn in file["functions"]:
            functions[path, fn["line"], fn["name"]] = fn
        for text in file["skipped"]:
            match = re.fullmatch(r"(.+) at line (\d+): (.+)", text)
            if not match:
                raise SystemExit(f"Unknown skip format: {text}")
            name, line, reason = match.groups()
            skipped[path, int(line), name] = reason
    if (len(functions), len(skipped)) != (scan["summary"]["functions"], scan["summary"]["skipped"]):
        raise SystemExit("Duplicate signature identity in benchmark")
    return functions, skipped


def compare(baseline, current, root, output):
    old, excluded = signature_sets(baseline, root)
    new, remaining = signature_sets(current, root)
    lost = old.keys() - new.keys()
    if lost:
        raise SystemExit(f"Regressed baseline signatures: {sorted(lost)}")
    recovered = excluded.keys() & new.keys()
    extra = new.keys() - old.keys() - excluded.keys()
    retired = excluded.keys() - new.keys() - remaining.keys()
    print(f"{len(recovered)} of {len(excluded)} previously skipped entries now analyzed. "
          f"{len(extra)} additional functions discovered. {len(retired)} entries retired.")
    rows = []
    counts = Counter()
    for key in sorted(excluded):
        path, line, name = key
        if key in recovered:
            fn = new[key]
            fields = set(fn["branches"][0]["fields"])
            whole = set(fn.get("whole_values", []))
            status = "Whole values" if whole == fields else "Mixed" if whole else "Concrete"
            detail = ", ".join(f"`{k}`" for k in sorted(fields))
        elif key in remaining:
            status = "Skipped"
            detail = remaining[key]
        else:
            status = "Retired"
            detail = "Function pointer declaration" if name == "(" else "No longer encountered"
        counts[status] += 1
        link = f"https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/{path}#L{line}"
        rows.append(f"| [{path.removesuffix('/src/lib.rt')} L{line}]({link}) | `{name}` | {status} | {detail} |")
    print(dict(counts))
    if output:
        header = [
            "# Rechecking the v0.3 skips", "",
            f"v0.4 analyzed **{len(recovered)} of the {len(excluded)} previously skipped entries**. "
            f"All {len(old)} original functions stayed in scope. The {len(extra)} newly discovered "
            "functions are excluded from the table.", "",
            "Rows match the same file, declaration line and qualified name. Concrete means resolved "
            "primitive values or field paths. Whole values have no inferred internal fields. "
            "Mixed rows contain both. These categories describe analysis scope, not correctness. "
            "See [validation](validation.md) for the selection rule and reproduction steps.", "",
            "| Upstream source | Name | v0.4 | Tracked paths or reason |", "| --- | --- | --- | --- |",
        ]
        output.write_text("\n".join(header + rows) + "\n", encoding="utf-8")


def compare_abstract(v03, v04, current, root, output):
    """Freeze cohort membership before looking at the new scanner's results."""
    _, original = signature_sets(v03, root)
    old, skipped = signature_sets(v04, root)
    new, remaining = signature_sets(current, root)
    cohort = {k for k in original.keys() & skipped.keys()
              if skipped[k] != "no supported result or mutable parameter"}
    if len(original) != 164 or len(cohort) != 42:
        raise SystemExit("Expected 164 v0.3 skips and 42 v0.4 targets. Check revisions and inputs.")
    lost = old.keys() - new.keys()
    missing = cohort - new.keys() - remaining.keys()
    if lost or missing:
        raise SystemExit(f"Lost functions: {sorted(lost)}. Missing targets: {sorted(missing)}")
    changed = [k for k in old if old[k]["branches"] != new[k]["branches"]]
    if changed:
        raise SystemExit(f"Previous field labels changed. Inspect: {sorted(changed)}")

    rows, counts, labels = [], Counter(), Counter()
    for path, line, name in sorted(cohort):
        key = path, line, name
        if key in remaining:
            scope, finding, detail = "Unresolved", "Skipped", remaining[key]
        else:
            fn = new[key]
            kinds = set(fn.get("abstract_outputs", {}).values())
            kinds.update(fn.get("specs", []))
            scope = ", ".join(sorted(kinds)) or "Concrete"
            statuses = set()
            details = []
            for branch in fn["branches"]:
                prefix = "" if len(fn["branches"]) == 1 else branch["condition"] + " "
                for field, value in branch["fields"].items():
                    statuses.add(value)
                    details.append(f"{prefix}`{field}` {value}")
            for member in fn.get("trait_members", []):
                details.append(f"member `{member}`")
            detail = ", ".join(details)
            if statuses == {"unknown"}:
                finding = "Unknown only"
            elif statuses == {"unmentioned"}:
                finding = "Omissions only"
            elif "unmentioned" in statuses:
                finding = "Mixed"
            else:
                finding = "Reference found"
        counts[scope] += 1
        labels[finding] += 1
        link = f"https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/{path}#L{line}"
        rows.append(f"| [{path.removesuffix('/src/lib.rt')} L{line}]({link}) | `{name}` | {scope} | {finding} | {detail} |")
    parsed = len(cohort) - labels["Skipped"]
    definite = parsed - labels["Unknown only"]
    extra = len(new.keys() - old.keys() - cohort)
    print(f"{parsed}/{len(cohort)} targets analyzed, {definite} with a non-unknown label. "
          f"Retained all {len(old)}. {extra} additional functions outside the targets.")
    print(dict(counts), dict(labels))
    if output:
        header = [
            "# Rechecking the 42 remaining signatures", "",
            f"v0.5 analyzed **{parsed} of {len(cohort)}**. **{definite}** yielded a reference or omission. "
            f"{labels['Unknown only']} yielded only unknowns and {labels['Skipped']} were skipped.", "",
            f"All {len(old)} previously supported functions retained their field labels. "
            f"The {extra} additional functions outside the cohort are excluded from this table.", "",
            "The cohort comes from the [original 164](coverage.md) and v0.4 skip reasons. "
            "Each entry matches the upstream file, declaration line and qualified name. "
            "See [validation](validation.md) for reproduction steps.", "",
            "An omission means no explicit reference was found. Whole-value checks leave storage and callable behavior "
            "outside the analysis. A trait member can be named independently of the returned value. "
            "Mixed means both a reference and an omission occurred in the same function.", "",
            "| Upstream source | Function | Scope | Finding | Evidence |",
            "| --- | --- | --- | --- | --- |",
        ]
        output.write_text("\n".join(header + rows) + "\n", encoding="utf-8")


def check_bazel(report, tests, base, temp):
    """Hold all 86 source files constant and add the two explicit dependency edges."""
    workspace = temp / "workspace"
    root = workspace / "tests"
    shutil.copytree(base, root)
    for package in ("programs/destructors/layers/low", "programs/destructors/layers/mid",
                    "prover/imported_variants", "prover/spec_names"):
        source = tests / package / "BUILD.bazel"
        if source.is_symlink() or not source.is_file():
            raise SystemExit(f"Expected a regular build file at {source}")
        shutil.copyfile(source, root / package / "BUILD.bazel")
    isolated, _ = signature_sets(report("analyze", workspace), root)
    linked, _ = signature_sets(report("analyze", workspace, "--bazel"), root)
    expected = {
        ("programs/destructors/layers/mid/src/lib.rt", 10, "ticket"): {"result.field-0": "unmentioned"},
        ("prover/imported_variants/src/lib.rt", 21, "of_another_crate"): {"result": "equality"},
    }
    gained = linked.keys() - isolated.keys()
    changed = [k for k, fn in isolated.items() if linked.get(k) != fn]
    if changed or gained != expected.keys():
        raise SystemExit(f"Unexpected cross-crate changes: {changed}, gained: {sorted(gained)}")
    for key, fields in expected.items():
        if linked[key]["branches"][0]["fields"] != fields:
            raise SystemExit(f"Incorrect cross-crate evidence for {key}")
    print(f"Same sources with four BUILD.bazel files: {len(isolated)} → {len(linked)}. "
          "Both imported outputs matched. Previous results unchanged.")


def check_modules(report, tests, base, temp):
    """Keep the source bytes fixed and change only module visibility."""
    linked, isolated = temp / "linked", temp / "isolated"
    original = {}
    for lib in sorted(base.rglob("lib.rt")):
        for path in sorted((tests / lib.relative_to(base).parent).glob("*.rt")):
            if path.is_symlink() or not path.is_file():
                continue
            relative = path.relative_to(tests)
            separate = Path(str(len(original))) / path.name
            original[separate.as_posix()] = relative.as_posix()
            data = path.read_bytes()
            for copy in (linked / relative, isolated / separate):
                copy.parent.mkdir(parents=True, exist_ok=True)
                copy.write_bytes(data)
    together, _ = signature_sets(report("analyze", linked), linked)
    alone, _ = signature_sets(report("analyze", isolated), isolated)
    detached = {(original[path], line, name) for path, line, name in alone}
    gained = together.keys() - detached
    lost = detached - together.keys()
    print(f"{len(original)} files, {len(detached)} functions in isolation, "
          f"{len(together)} with module resolution. Gained {sorted(gained)}, lost {sorted(lost)}.")
    path = "prover/derives/indexes/src/claims.rt"
    expected = {
        (path, 27, "clone_node"): {"result.value": "equality", "result.parent.index": "unmentioned"},
        (path, 63, "clone_point"): {"result.weight": "equality", "result.arrow.to.index": "unmentioned"},
    }
    for key, fields in expected.items():
        if key not in gained or together[key]["branches"][0]["fields"] != fields:
            raise SystemExit(f"Expected cross-file resolution of {key} to yield {fields}")


def try_clauses(base, repaired, suggestions):
    """Insert suggestions only in temporary copies of the pinned examples."""
    shutil.copytree(base, repaired)
    for r in sorted(suggestions, key=lambda r: -r["declaration_line"]):
        file = repaired / r["path"]
        lines = file.read_text(encoding="utf-8").splitlines(keepends=True)
        start = r["declaration_line"]
        body = next(i for i in range(start, len(lines)) if lines[i].strip() == "{")
        indent = lines[body].split("{")[0] + "    "
        lines.insert(body, indent + r["suggestion"] + "\n")
        file.write_text("".join(lines), encoding="utf-8")


def check_unknowns(old, scan, base):
    """Match the original ten keys and allow only the eight specified label changes."""
    expected = {
        ("programs/levels/block/src/lib.rt", "keep", "result"): "mentioned",
        ("programs/orders/sorted/src/lib.rt", "Pair::new", "result.high"): "conditional",
        ("programs/orders/sorted/src/lib.rt", "Pair::new", "result.low"): "conditional",
        ("programs/quadratic/roots/src/lib.rt", "exponent", "result"): "conditional",
        ("programs/queue/tree/src/lib.rt", "visit", "tree.new"): "conditional",
        ("prover/clause_names/src/lib.rt", "Point::later", "result.x"): "equality",
        ("prover/clause_names/src/lib.rt", "Point::by_triple", "result.x"): "equality",
        ("prover/clause_names/src/lib.rt", "Point::by_rule", "result.x"): "equality",
        ("prover/derives/rings/src/lib.rt", "bud", "result.children"): "unknown",
        ("prover/derives/rings/src/lib.rt", "bud", "result.value"): "unknown",
    }
    baseline, _ = signature_sets(old, base)
    check = deepcopy(scan)
    current, _ = signature_sets(check, base)
    for key, fn in baseline.items():
        for i, branch in enumerate(fn["branches"]):
            for field, label in branch["fields"].items():
                if label != "unknown":
                    continue
                target = current[key]["branches"][i]
                wanted = expected.pop((key[0], key[2], field))
                if target["fields"][field] != wanted or branch["condition"] != "all returns":
                    raise SystemExit(f"Unexpected evidence for {key} {field}: {target}")
                if wanted == "conditional":
                    guards = target["conditions"].pop(field)
                    if len(set(guards)) != (2 if key[2] == "Pair::new" else 1):
                        raise SystemExit(f"Lost a guard for {key} {field}")
                    if not target["conditions"]:
                        del target["conditions"]
                target["fields"][field] = label
    if (expected or old["summary"]["unknown"] != 10
            or scan["summary"] != dict(old["summary"], unknown=2, unknown_only_functions=1)):
        raise SystemExit("Expected exactly eight of ten unknowns resolved on identical sources")
    check["summary"] = old["summary"]
    if check != old:
        raise SystemExit("Unexpected changes outside the eight matched fields")


def check_specs(report, tests, base, temp, scan):
    """Hold the sources fixed, add one real helper, then try one direct equality."""
    root = temp / "specs"
    shutil.copytree(base, root)
    helper = Path("prover/derives/rings/specs/Lib.antt")
    if (tests / helper).is_symlink() or not (tests / helper).is_file():
        raise SystemExit(f"Missing upstream spec file at {tests / helper}")
    (root / helper).parent.mkdir(parents=True)
    shutil.copyfile(tests / helper, root / helper)
    linked = report("analyze", root, "--specs")
    before, skipped = signature_sets(scan, base)
    after, excluded = signature_sets(linked, root)
    key = ("prover/derives/rings/src/lib.rt", 12, "bud")
    changed = {k for k in before if before[k] != after.get(k)}
    if (changed != {key} or before.keys() != after.keys() or skipped != excluded
            or after[key]["branches"][0]["fields"] != {
                "result.children": "mentioned", "result.value": "unmentioned"}
            or after[key]["spec_helper"] != {"name": "count", "line": 11}
            or linked["summary"] != dict(scan["summary"], unknown=0, unknown_only_functions=0, gaps=132)):
        raise SystemExit("Expected only the two bud labels to change with the helper")
    fixed = temp / "specs_with_clause"
    try_clauses(root, fixed, [{"path": key[0], "declaration_line": key[1],
                               "suggestion": "ensures { result.value ≡ value }"}])
    for a, b, level, code in ((root, fixed, "improvement", 0), (fixed, root, "regression", 1)):
        changes = report("diff", a, b, "--specs", "--fail-on", "regression", expected=code)
        actual = [(r["path"], r["function"], r["field"], r["level"]) for r in changes["findings"]]
        if actual != [(key[0], key[2], "result.value", level)]:
            raise SystemExit(f"Unexpected spec-aware changes: {actual}")
    print("One extra Lib.antt resolved both bud fields. 0 unknown, 132 gaps. "
          "The direct value clause and its removal changed only result.value.")


def check_review(report, base, temp, v06):
    """Freeze the v0.6 review cohort and check edits in both directions."""
    old = json.loads(subprocess.check_output([v06, "analyze", base, "--triage", "--json"]))
    current = report("analyze", base, "--triage")
    triage = current.pop("triage")
    baseline = old.pop("triage")
    check_unknowns(old, current, base)
    if baseline["review"] != 8 or "review_summary" in baseline:
        raise SystemExit("Expected exactly eight original v0.6 review rows")
    # Preserve the original fields, reasons, tiers and suggestions on all 131 rows.
    def original(row):
        row = dict(row)
        row.pop("assessment", None)
        if row["tier"] == "review":
            row.pop("suggestion", None)
        return row

    if [original(r) for r in triage["findings"]] != baseline["findings"]:
        raise SystemExit("Changed v0.6 triage rows")
    cases = [r for r in triage["findings"] if r["tier"] == "review"]
    expected = {
        ("Pair::raise", "self.new.high"): ("candidate", "guarded_update", "mentioned"),
        ("twice", "result.first.byte"): ("candidate", "returned_input", "equality"),
        ("keeps_key", "result.size"): ("candidate", "derived_copy", "equality"),
        ("keeps_key", "result.memo.hits"): ("explained", "custom_clone_reset", None),
        ("any_suit", "result"): ("explained", "associated_constant", None),
        ("greet", "result"): ("open", "io_only", None),
        ("last_piece", "shape.new"): ("open", "dynamic_state", None),
        ("checked", "result"): ("open", "insufficient_evidence", None),
    }
    if triage["review_summary"] != {"candidate": 3, "explained": 2, "open": 3}:
        raise SystemExit("Unexpected review counts")
    proposals, changes = [], []
    for row in cases:
        row["path"] = Path(row["path"]).relative_to(base).as_posix()
        key = row["function"], row["field"]
        status, signal, label = expected.pop(key)
        assessment = row["assessment"]
        if (assessment["status"], assessment["signal"]) != (status, signal):
            raise SystemExit(f"Unexpected assessment for {key}: {assessment}")
        if ("suggestion" in row) != bool(label):
            raise SystemExit(f"Wrong suggestion policy for {key}")
        if label:
            proposals.append(row)
            changes.append((row["path"], *key, "improvement", "unmentioned", label))
    if expected:
        raise SystemExit(f"Missing review cases: {expected}")
    edited = temp / "reviewed"
    try_clauses(base, edited, proposals)
    after = report("analyze", edited, "--triage")
    if (after["summary"] != dict(current["summary"], gaps=128)
            or after["triage"]["review_summary"] != {"candidate": 0, "explained": 2, "open": 3}):
        raise SystemExit("Unexpected outcome after adding review clauses")
    reverse = [(p, n, f, "regression", new, old) for p, n, f, _, old, new in changes]
    for before, after, wanted, code in ((base, edited, changes, 0), (edited, base, reverse, 1)):
        rows = report("diff", before, after, "--fail-on", "regression", expected=code)["findings"]
        actual = [(r["path"], r["function"], r["field"], r["level"], r["before"], r["after"])
                  for r in rows]
        if sorted(actual) != sorted(wanted):
            raise SystemExit(f"Unexpected review diff: {actual}")
    print("Matched all eight review cases. Three exact improvements, three reverse regressions, "
          "two explained and three open.")


def check_triage(report, scan, base, temp, output):
    """Match every raw gap and try the three preservation clauses on copies."""
    ranked = report("analyze", base, "--fail-on-priority", expected=1)
    triage = ranked.pop("triage")
    if ranked != scan:
        raise SystemExit("Triage changed the raw report")
    functions, _ = signature_sets(scan, base)
    raw = Counter((*key, b["line"], b["condition"], field)
                  for key, fn in functions.items() for b in fn["branches"]
                  for field, value in b["fields"].items() if value == "unmentioned")
    rows = triage["findings"]
    for row in rows:
        row["path"] = Path(row["path"]).relative_to(base).as_posix()
    ranked_keys = Counter((r["path"], r["declaration_line"], r["function"],
                           r["line"], r["condition"], r["field"]) for r in rows)
    tiers = Counter(r["tier"] for r in rows)
    if (ranked_keys != raw or len(rows) != scan["summary"]["gaps"]
            or tiers != {"priority": 3, "review": 8, "backlog": 120}
            or any(triage[k] != v for k, v in tiers.items())
            or sum(not r["has_postcondition"] for r in rows) != 123
            or len({(r["path"], r["declaration_line"], r["function"])
                    for r in rows if not r["has_postcondition"]}) != 106
            or len({key[:3] for key in raw}) != 113):
        raise SystemExit(f"Unexpected gap partition: {tiers}. Check inputs and scanner.")
    expected = {
        ("programs/keyed/pairs/src/lib.rt", "Pair::raise", "self.new.low"),
        ("programs/keyed/pairs/src/lib.rt", "Pair::raise", "self.new.note"),
        ("prover/derives/indexes/src/lib.rt", "clear", "link.new.next"),
    }
    priority = [r for r in rows if r["tier"] == "priority"]
    if {(r["path"], r["function"], r["field"]) for r in priority} != expected:
        raise SystemExit("Unexpected preservation candidates")
    repaired = temp / "repaired"
    try_clauses(base, repaired, priority)
    changes = report("diff", base, repaired)["findings"]
    improved = {(r["path"], r["function"], r["field"]) for r in changes
                if (r["level"], r["before"], r["after"]) == ("improvement", "unmentioned", "preserved")}
    after = report("analyze", repaired, "--fail-on-priority")
    if (len(changes) != 3 or improved != expected or after["triage"]["priority"]
            or after["summary"] != dict(scan["summary"], gaps=128)):
        raise SystemExit("Suggested clauses did not isolate the three expected improvements")
    print("Ranked all 131 gaps. Three preservation suggestions changed only the expected fields.")
    lines = [
        "# Reviewing the 131 omissions", "",
        "The same 86 files yield 131 unmentioned field/outcome pairs across 113 functions. "
        "Of these, 123 come from functions without an explicit return postcondition. "
        "The 10 unknown pairs are counted separately.", "",
        "The three priority rows are candidates for a stronger contract. Adding their suggested "
        "clauses to temporary copies changes just those rows to `preserved`. This checks scanner "
        "behavior only. See [the manual review and reproduction steps](validation.md#reviewing-omissions) "
        "for context, including why the remaining 128 cannot be dismissed as false positives.", "",
    ]
    for tier in ("priority", "review", "backlog"):
        lines.extend([f"## {tier.title()} ({tiers[tier]})", "",
                      "| Source | Function | Outcome | Field | Reason |",
                      "| --- | --- | --- | --- | --- |"])
        for r in rows:
            if r["tier"] != tier:
                continue
            path, line = r["path"], r["line"]
            link = f"https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/{path}#L{line}"
            reason = r["suggestion"] if tier == "priority" else r["reason"]
            lines.append(f"| [{path.removesuffix('/src/lib.rt')} L{line}]({link}) | "
                         f"`{r['function']}` | {r['condition']} | `{r['field']}` | `{reason}` |")
        lines.append("")
    output.write_text("\n".join(lines), encoding="utf-8")


def run():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tests", type=Path, help="Path to rattle/tests")
    parser.add_argument("--bin", default="target/release/rattle-cover")
    parser.add_argument("--baseline", help="v0.3 executable for a matched comparison")
    parser.add_argument("--report", type=Path, help="Write the matched comparison as Markdown")
    parser.add_argument("--v04", help="v0.4 executable for the matched 42-signature comparison")
    parser.add_argument("--abstract-report", type=Path, help="Write the 42-signature comparison")
    parser.add_argument("--triage-report", type=Path, help="Check and list all 131 ranked omissions")
    parser.add_argument("--v05", help="Compare the complete raw report to this v0.5 executable")
    parser.add_argument("--v06", help="Check the eight review cases against a v0.6 executable")
    parser.add_argument("--v07", help="Check every v0.7 unknown and unchanged field on identical sources")
    parser.add_argument("--with-specs", action="store_true",
                        help="Read the pinned rings helper separately from the source-only comparison")
    parser.add_argument("--with-bazel", action="store_true",
                        help="Check the two remaining imports using the four original BUILD.bazel files")
    parser.add_argument("--with-modules", action="store_true",
                        help="Also check sibling modules against isolated files at the pinned revision")
    args = parser.parse_args()
    if (args.report or args.v04) and not args.baseline:
        parser.error("--report and --v04 need --baseline")
    if args.abstract_report and not (args.v04 and (args.v05 or args.v07)):
        parser.error("--abstract-report needs --baseline, --v04 and a historical --v05 or --v07 binary")
    if args.report and not args.v04:
        parser.error("--report reproduces the historical table and needs --v04")

    def report(*command, expected=0):
        proc = subprocess.run([args.bin, *command, "--json"], stdout=subprocess.PIPE, text=True)
        if proc.returncode != expected:
            raise SystemExit(f"{command} exited {proc.returncode}, expected {expected}")
        return json.loads(proc.stdout)

    with tempfile.TemporaryDirectory() as temp:
        base, changed = Path(temp) / "base", Path(temp) / "changed"
        for group in ("programs", "prover"):
            for src in (args.tests / group).rglob("src/lib.rt"):
                if src.is_symlink() or not 300 < src.stat().st_size < 50000:
                    continue
                relative = src.relative_to(args.tests)
                for dest in (base, changed):
                    (dest / relative).parent.mkdir(parents=True, exist_ok=True)
                    (dest / relative).write_bytes(src.read_bytes())
        scan = report("analyze", base)
        print(len(scan["files"]), "files", scan["summary"])
        historical = None
        for version, binary in (("v0.5", args.v05), ("v0.7", args.v07)):
            if binary:
                historical = json.loads(subprocess.check_output([binary, "analyze", base, "--json"]))
                check_unknowns(historical, scan, base)
                print(f"Matched {version}. Eight of ten unknowns resolved, all other evidence unchanged.")
        if args.with_specs:
            check_specs(report, args.tests, base, Path(temp), scan)
        if args.baseline:
            old = json.loads(subprocess.check_output([args.baseline, "analyze", base, "--json"]))
            if args.v04:
                v04 = json.loads(subprocess.check_output([args.v04, "analyze", base, "--json"]))
                compare(old, v04, base, args.report)
                if historical is not None:
                    compare_abstract(old, v04, historical, base, args.abstract_report)
            else:
                compare(old, scan, base, None)
        if args.triage_report:
            check_triage(report, scan, base, Path(temp), args.triage_report)
        if args.v06:
            check_review(report, base, Path(temp), args.v06)
        if args.with_bazel:
            check_bazel(report, args.tests, base, Path(temp))
        if args.with_modules:
            check_modules(report, args.tests, base, Path(temp))
        if report("diff", base, changed)["findings"]:
            raise SystemExit("identical snapshots produced findings")
        cases = CASES + ABSTRACT_CASES
        for path, name, clause, _ in cases:
            file = changed / path
            src = file.read_text(encoding="utf-8")
            kind = "ensures io" if name == "greet" else "ensures"
            needle = kind + " { " + clause + " }"
            start = src.index("fn " + name)
            end = src.index("\n{", start)
            header = src[start:end]
            if header.count(needle) != 1:
                raise SystemExit(f"Expected exactly one fixture clause in {path}")
            file.write_text(src[:start] + header.replace(needle, "") + src[end:], encoding="utf-8")
        diff = report("diff", base, changed, "--fail-on", "regression", expected=1)
        actual = sorted((Path(row["path"]), row["function"], row["field"], row["level"])
                        for row in diff["findings"])
        expected = sorted((Path(p), f, k, "regression") for p, f, _, k in cases)
        if actual != expected:
            raise SystemExit(f"Expected {expected}, saw {actual}")
        if args.triage_report:
            ranked = report("analyze", changed, "--triage")["triage"]["findings"]
            removed = {(path, name, field) for path, name, _, field in cases}
            labels = Counter(r["tier"] for r in ranked
                             if (Path(r["path"]).relative_to(changed).as_posix(),
                                 r["function"], r["field"]) in removed)
            if labels != {"backlog": len(cases)}:
                raise SystemExit(f"Recheck the documented deletion experiment: {labels}")
            print(f"Single-snapshot tiers for the deliberate removals: {dict(labels)}")
        print(f"Matched all {len(cases)} deliberate omissions. Identical snapshots had no findings.")


if __name__ == "__main__":
    run()
