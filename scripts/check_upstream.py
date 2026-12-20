"""Repeat the source-only compatibility check with a local copy of rattle/tests."""

import argparse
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


def run():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tests", type=Path, help="Path to rattle/tests")
    parser.add_argument("--bin", default="target/release/rattle-cover")
    args = parser.parse_args()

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
