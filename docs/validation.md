# Checking against Anthropic’s examples

The scanner was tested with a subset of [Rattle’s initial release](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests). The compatibility check uses a local copy of `rattle/tests`, Python 3.9 or later and the release build. It writes temporary copies and never edits the upstream checkout.

```sh
cargo build --release --locked
cargo install --locked --git https://github.com/shbhmrzd/rattle-cover.git \
  --rev 0aed6a2413927218622068d2db5399bb7e7c379b --root target/baseline rattle-cover
python3 scripts/check_upstream.py ../rattle/rattle/tests \
  --baseline target/baseline/bin/rattle-cover --report target/coverage.md --with-modules
cmp docs/coverage.md target/coverage.md
```

The script selects files ending in `src/lib.rt` under `programs/` and `prover/` with sizes strictly between 300 and 50,000 bytes. At the pinned revision this produced 86 files. It compares two identical copies, removes one specific postcondition in each of four temporary files and checks the exact list of findings.

| Example | Expected field after removing the clause |
| --- | --- |
| [second](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/programs/assuming/numbers/src/lib.rt) | `result` |
| [clear](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/programs/by_hand/borrows/src/lib.rt) | `target.new` |
| [replace](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/programs/families/store/src/lib.rt) | `result` |
| [keeps_key](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/prover/clones/claims/src/lib.rt) | `result.memo.key` |

## Matched results with v0.4.0

The [comparison table](coverage.md) tracks every skipped entry by relative path, declaration line and qualified name. The 86-file sample contains only entry points, so improvements here reflect the supported signatures, type shapes and contract syntax. Module resolution is measured separately below.

| Same 86 files | v0.3 | v0.4 |
| --- | ---: | ---: |
| Analyzed functions | 124 | 220 |
| Skipped entries | 164 | 108 |
| Field and outcome pairs | 130 | 257 |
| Unmentioned pairs | 54 | 98 |
| Unknown pairs | 7 | 8 |

All 124 previously analyzed functions remained in scope. The scanner picked up **75 of the original 164 skips (45.7%)** and 21 additional functions it had previously passed over.

| Status of the original skips | Entries |
| --- | ---: |
| Resolved fields or scalar outputs only | 23 |
| Both concrete paths and whole values | 5 |
| Whole values only | 47 |
| No supported result or mutable parameter | 45 |
| Other unsupported types or contracts | 42 |
| Function pointer declarations previously counted as functions | 2 |

The new skip total includes 87 of the original entries and 21 newly encountered ones. Among the 220 supported functions there are 78 whole-value output paths. Treat these as checks for explicit references to the value. They cannot tell you which internal fields are covered. More fields are in scope, so raw gap counts across versions have different denominators.

Both versions reported zero findings on identical copies and exactly four regressions on the four controlled edits.

## Cross-file check

With `--with-modules`, the script adds the 11 sibling `.rt` files from the selected source directories. It scans the same 97 files twice with v0.4, once with each file in a separate directory and once with the original layout. The first scan supported 248 functions. The second supported 250 and lost none.

- [clone_node](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/prover/derives/indexes/src/claims.rt#L27) imports `Node` from [lib.rt](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/prover/derives/indexes/src/lib.rt#L19). Its postcondition equates `result.value` to the input value. The scanner follows `Id<Node>` to find `result.parent.index` unmentioned.
- [clone_point](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/prover/derives/indexes/src/claims.rt#L63) has an equality on `result.weight`. Its `result.arrow.to.index` path is unmentioned.

These two functions live in a sibling file outside the original sample. Neither counts toward the 75 recovered entries.

## Observed results with v0.3.0

- 124 supported functions in 48 files, with 164 signatures skipped. Version 0.2.0 recognized 84 functions in the same sample.
- 54 unmentioned fields and 7 unknowns across 130 field/outcome pairs in the original files. This counts syntactic omissions, including intentional ones.
- Zero findings between identical copies. Exactly four regressions after the four controlled edits.

These fixtures test specific scanner behavior. They do not establish a general detection rate. The script does not compile the fixtures, verify proofs or identify defects in Anthropic’s code. The [booking examples](../examples/) and [integration tests](../tests/) exercise explicit branch comparisons separately.
