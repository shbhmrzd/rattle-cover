"""Repeat the source-only compatibility check with a local copy of rattle/tests."""

import argparse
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


def run():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tests", type=Path, help="Path to rattle/tests")
    parser.add_argument("--bin", default="target/release/rattle-cover")
    parser.add_argument("--baseline", help="v0.3 executable for a matched comparison")
    parser.add_argument("--report", type=Path, help="Write the matched comparison as Markdown")
    parser.add_argument("--v04", help="v0.4 executable for the matched 42-signature comparison")
    parser.add_argument("--abstract-report", type=Path, help="Write the 42-signature comparison")
    parser.add_argument("--with-bazel", action="store_true",
                        help="Check the two remaining imports using the four original BUILD.bazel files")
    parser.add_argument("--with-modules", action="store_true",
                        help="Also check sibling modules against isolated files at the pinned revision")
    args = parser.parse_args()
    if (args.report or args.v04) and not args.baseline:
        parser.error("--report and --v04 need --baseline")
    if args.abstract_report and not args.v04:
        parser.error("--abstract-report needs --baseline and --v04")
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
        if args.baseline:
            old = json.loads(subprocess.check_output([args.baseline, "analyze", base, "--json"]))
            if args.v04:
                v04 = json.loads(subprocess.check_output([args.v04, "analyze", base, "--json"]))
                compare(old, v04, base, args.report)
                compare_abstract(old, v04, scan, base, args.abstract_report)
            else:
                compare(old, scan, base, None)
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
        print(f"Matched all {len(cases)} deliberate omissions. Identical snapshots had no findings.")


if __name__ == "__main__":
    run()
