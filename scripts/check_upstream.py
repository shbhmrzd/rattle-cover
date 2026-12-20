"""Repeat the source-only compatibility check with a local copy of rattle/tests."""

import argparse
from collections import Counter
import re
import json
import subprocess
import tempfile
from pathlib import Path

# Files are read at the initial release, never executed. The edits below
# are deliberate omissions in temporary copies of four real postconditions.
CASES = [
    ("programs/assuming/numbers/src/lib.rt", "second", "result ≡ b", "result"),
    ("programs/by_hand/borrows/src/lib.rt", "clear", "target.new ≡ 0", "target.new"),
    ("programs/families/store/src/lib.rt", "replace", "result ≡ new", "result"),
    ("prover/clones/claims/src/lib.rt", "keeps_key",
     "result.memo.key ≡ cache.now.memo.key", "result.memo.key"),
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
    parser.add_argument("--with-modules", action="store_true",
                        help="Also check sibling modules against isolated files at the pinned revision")
    args = parser.parse_args()
    if args.report and not args.baseline:
        parser.error("--report needs --baseline")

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
            compare(old, scan, base, args.report)
        if args.with_modules:
            check_modules(report, args.tests, base, Path(temp))
        if report("diff", base, changed)["findings"]:
            raise SystemExit("identical snapshots produced findings")
        for path, name, clause, _ in CASES:
            file = changed / path
            src = file.read_text(encoding="utf-8")
            needle = "ensures { " + clause + " }"
            start = src.index("fn " + name)
            end = src.index("\n{", start)
            header = src[start:end]
            if header.count(needle) != 1:
                raise SystemExit(f"Expected exactly one fixture clause in {path}")
            file.write_text(src[:start] + header.replace(needle, "") + src[end:], encoding="utf-8")
        diff = report("diff", base, changed, "--fail-on", "regression", expected=1)
        actual = sorted((Path(row["path"]), row["function"], row["field"], row["level"])
                        for row in diff["findings"])
        expected = sorted((Path(p), f, k, "regression") for p, f, _, k in CASES)
        if actual != expected:
            raise SystemExit(f"Expected {expected}, saw {actual}")
        print("Matched all four deliberate omissions. Identical snapshots had no findings.")


if __name__ == "__main__":
    run()
