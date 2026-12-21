#!/usr/bin/env python3
"""Reproduce the v0.9 survey from a local clone. Never check out or edit upstream."""
import argparse
import io
import json
import posixpath
import subprocess
from collections import Counter, defaultdict
from pathlib import Path

REV = "3237c1496bb7566637d2bacf51c67d8c984d4e56"
URL = "https://github.com/anthropics/rattle"
EXPECTED = {
    "rattle/tests/errors/syntax.rt": "expected closing }",
    "rattle/tests/errors/tests/unread_text.rt": "expected closing }",
}
PROFILES = {
    "Source": [],
    "Source + specs": ["--specs"],
    "Source + Bazel": ["--bazel"],
    "All inputs": ["--bazel", "--specs"],
}


def require(ok, message):
    if not ok:
        raise SystemExit(message)


def inventory(repo):
    """Check the Git tree independently, including destinations of source aliases."""
    def git(*args, data=None):
        return subprocess.check_output(["git", *args], cwd=repo, input=data)

    files, links = set(), {}
    for record in git("ls-tree", "--full-tree", "-rz", REV).split(b"\0"):
        if not record.endswith(b".rt"):
            continue
        meta, path = record.decode().split("\t", 1)
        mode, kind, oid = meta.split()
        require(kind == "blob", path)
        if mode == "120000":
            links[path] = oid
        else:
            require(mode in {"100644", "100755"}, path)
            files.add(path)

    data = "".join(oid + "\n" for oid in links.values()).encode()
    blobs = io.BytesIO(git("cat-file", "--batch", data=data))
    for path, oid in links.items():
        key, kind, size = blobs.readline().decode().split()
        require(key == oid and kind == "blob", path)
        target = blobs.read(int(size)).decode()
        require(blobs.read(1) == b"\n", path)
        dest = posixpath.normpath(posixpath.join(posixpath.dirname(path), target))
        require(dest in files, f"Link to an uncounted file at {path}")
    for path in EXPECTED:
        diagnostic = git("show", REV + ":" + path[:-3] + ".stderr")
        require(b"this brace is never closed" in diagnostic, path)
    return files, sorted(links)


def run(repo, binary, flags, files, links):
    cmd = [binary, "survey", "--git", REV, "--json", *flags]
    proc = subprocess.run(cmd, cwd=repo, stdout=subprocess.PIPE)
    require(proc.returncode == 1, f"Expected partial report, got {proc.returncode}")
    r = json.loads(proc.stdout)
    require(r["schema_version"] == 1 and r["input"] == REV and r["mode"] == "git", cmd)
    require(r["bazel"] == ("--bazel" in flags) and r["specs"] == ("--specs" in flags), cmd)
    require(r["errors"] == EXPECTED, f"Unexpected errors {r['errors']}")
    require(r["symlinks"] == links, "Git symlink inventory differs")
    require(set(r["files"]) == files - EXPECTED.keys(), "Git source inventory differs")
    require(r["source_paths"] == len(files) + len(links), "Path count differs")
    require(r["regular_files"] == len(files), "Regular file count differs")
    require(r["scanned_files"] == len(r["files"]), "Scanned file count differs")
    totals = Counter()
    for path, row in r["files"].items():
        c = row["counts"]
        require(c["skipped"] == len(row.get("skipped", [])), path)
        # This equality holds on the pinned corpus. Broken syntax can violate it.
        require(c["named_fn_tokens"] == c["analyzed"] + c["skipped"] + c["outside_scope"], path)
        require(c["field_outcomes"] == sum(c[k] for k in
                ("referenced", "conditional", "unknown", "unmentioned")), path)
        totals.update(c)
    active = sum(row["counts"]["analyzed"] > 0 for row in r["files"].values())
    require(r["files_with_functions"] == active, "Analyzed file count differs")
    require(dict(totals) == r["counts"], "Totals differ from per-file counts")
    require(sum(r["skip_reasons"].values()) == totals["skipped"], "Skip totals differ")
    return r


def source(path):
    return f"[`{path}`]({URL}/blob/{REV}/{path})"


def render(runs):
    r = runs["All inputs"]
    c = r["counts"]
    seen = c["analyzed"] + c["skipped"]
    gain = c["analyzed"] - runs["Source"]["counts"]["analyzed"]
    bazel = runs["Source + Bazel"]["counts"]
    areas = defaultdict(Counter)
    for path, row in r["files"].items():
        a = areas[path.split("/")[1]]
        a.update(row["counts"])
        a["files"] += 1
        a["active"] += row["counts"]["analyzed"] > 0

    lines = [f"""# How much of Rattle can we review?

v0.9 surveyed every tracked `.rt` path in [Anthropic’s Rattle repository at `{REV[:10]}`]({URL}/tree/{REV}).
This includes compiler code, libraries, tests, third-party sources, examples and tools.
The scope excludes other languages. Bazel metadata and matching AnTT helpers supply context only.

**{c['analyzed']:,} of {seen:,} encountered signatures ({c['analyzed']/seen:.1%})** yielded a report on at least one output.
Across the broader inventory of {c['named_fn_tokens']:,} named `fn` patterns, that share is **{c['analyzed']/c['named_fn_tokens']:.1%}**.
These figures measure syntactic reach. They say nothing about proof success or the correctness of an implementation.

## Source inventory

Of {r['source_paths']:,} tracked paths, {len(r['symlinks']):,} are symlinks to regular sources already counted.
The scanner read all {r['regular_files']:,} regular files, including source directories named `target`.
{r['scanned_files']:,} produced reports and {r['files_with_functions']:,} contained at least one analyzed function.
Both failures are negative tests whose expected diagnostics flag unclosed braces.
Their contents are excluded from all signature and field counts.
"""]
    for path in sorted(r["errors"]):
        lines.append(f"- {source(path)} and {source(path[:-3] + '.stderr')}")
    lines.append("""
## What dependency information changes

| Inputs | Analyzed | Skipped | Pairs | Referenced | Conditional | Unmentioned | Unknown |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |""")
    for profile, run in runs.items():
        m = run["counts"]
        lines.append(f"| {profile} | {m['analyzed']:,} | {m['skipped']:,} | {m['field_outcomes']:,} | "
                     f"{m['referenced']:,} | {m['conditional']:,} | {m['unmentioned']:,} | {m['unknown']:,} |")
    lines.append(f"""
With all inputs, the scanner analyzes {gain:,} more signatures than with source alone.
Bazel resolution exposes many more record fields. This changes the denominator for field comparisons.
Adding local specification helpers on top of Bazel changes the number of unknown pairs by {c['unknown'] - bazel['unknown']:+,}.
References change by {c['referenced'] - bazel['referenced']:+,} and unmentioned pairs by {c['unmentioned'] - bazel['unmentioned']:+,}.

## Where coverage varies

All remaining figures use `--bazel --specs`. The table counts only successfully scanned files.
A file with types alone can still supply context for another file.

| Under `rattle/` | Files | With analysis | Named `fn` | Outside scan | Skipped | Analyzed | With postcondition | Pairs | Unknown | Unmentioned |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |""")
    for name, a in sorted(areas.items(), key=lambda item: -item[1]["files"]):
        lines.append(f"| {name} | {a['files']:,} | {a['active']:,} | {a['named_fn_tokens']:,} | "
                     f"{a['outside_scope']:,} | {a['skipped']:,} | {a['analyzed']:,} | "
                     f"{a['with_postcondition']:,} | {a['field_outcomes']:,} | {a['unknown']:,} | {a['unmentioned']:,} |")
    lines.append(f"""
The lexer counts `fn` followed by a name and `(` or `<`, ignoring comments and quoted text.
The signature scan never reaches {c['outside_scope']:,} of these patterns.
Examples include extern blocks, traits, trait implementations, inline modules and nested declarations.
Macro tokens and invalid test programs can also match. This is an estimate of scope, without compiler validation.

## Why signatures were skipped

Each of the {c['skipped']:,} skipped signatures has one recorded reason.
The {c['no_output']:,} signatures without a supported output include ordinary unit-returning functions with no mutable arguments.

| Reason | Signatures |
| --- | ---: |""")
    for reason, count in sorted(r["skip_reasons"].items(), key=lambda item: -item[1]):
        lines.append(f"| {reason} | {count:,} |")
    lines.append(f"""
Three examples show where to start investigating these skips.

- [`joined_keys`]({URL}/blob/{REV}/rattle/compiler/backend/codegen/optimizing/passes/simplify/tests/shapes/src/cases.rt#L20) takes `&mut Run`. The scanner cannot expand its final state.
- [`UnixStream::pair`]({URL}/blob/{REV}/rattle/library/third_party/rust/std/src/os/unix/net.rt#L50) returns two streams wrapped in `io::Result`. The output model is unsupported.
- [`shifted`]({URL}/blob/{REV}/rattle/compiler/backend/codegen/optimizing/x86/select/src/vectors/lanes.rt#L49) returns `machine::Vreg`. The import remains unresolved with Bazel enabled.

## What the field counts mean

Of {c['field_outcomes']:,} field/outcome pairs, {c['field_outcomes'] - c['unknown']:,} ({1 - c['unknown']/c['field_outcomes']:.1%}) have a classification beyond unknown.
That includes pairs without any reference.

- {c['with_postcondition']:,} analyzed functions have a recognized postcondition. {c['with_reference']:,} have at least one reference, and {c['fully_referenced']:,} have references on every tracked field and outcome.
- {c['unknown_only']:,} functions yield only unknowns. Of {c['unknown']:,} unknown pairs, {c['unknown_state']:,} concern mutable state or IO. The compiler accounts for {areas['compiler']['unknown']:,} unknowns across all output kinds.
- {c['unmentioned_without_postcondition']:,} of {c['unmentioned']:,} unmentioned pairs come from functions without a recognized postcondition. The remaining {c['unmentioned'] - c['unmentioned_without_postcondition']:,} are candidates for closer inspection. Neither group is a defect count.

A pair is one output field on one modeled outcome. References include selectors, mentions, equalities and preservation.
Input-conditional evidence has its own column. Unknown means the scanner could not classify the evidence.
Large records and repeated outcomes can dominate the totals.

### Files with the most unknown pairs

| Source | Unknown | Total pairs |
| --- | ---: | ---: |""")
    for path, row in sorted(r["files"].items(), key=lambda item: -item[1]["counts"]["unknown"])[:5]:
        m = row["counts"]
        lines.append(f"| {source(path)} | {m['unknown']:,} | {m['field_outcomes']:,} |")
    lines.append(f"""
A useful next step is to resolve more mutable types and inspect whole-record predicates.
For example, [`link`]({URL}/blob/{REV}/rattle/compiler/backend/codegen/optimizing/homes/src/survey.rt#L211-L217)
uses `Keeps self.old self.new`. The predicate alone cannot tell the scanner which individual fields are preserved.
Treating every field as preserved would hide possible omissions.

[Reproduce this survey](validation.md#repository-survey) · [Interpret the JSON](analysis.md#repository-survey)
""")
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("repo", type=Path)
    parser.add_argument("--binary", type=Path, default=Path("target/release/rattle-cover"))
    parser.add_argument("--report", type=Path)
    args = parser.parse_args()
    version = subprocess.check_output([args.binary.resolve(), "--version"], text=True)
    require(version.strip() == "rattle-cover 0.9.0",
            "Use --binary with v0.9.0 for the historical survey. See docs/validation.md.")
    files, links = inventory(args.repo)
    runs = {name: run(args.repo, args.binary.resolve(), flags, files, links)
            for name, flags in PROFILES.items()}
    report = render(runs)
    if args.report:
        args.report.write_text(report, encoding="utf-8")
    else:
        print(report, end="")


if __name__ == "__main__":
    main()
