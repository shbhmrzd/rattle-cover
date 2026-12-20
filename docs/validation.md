# Checking against Anthropic’s examples

The scanner was tested with a subset of [Rattle’s initial release](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests). The compatibility check uses a local copy of `rattle/tests`, Python 3 and the release build. It writes temporary copies and never edits the upstream checkout.

```sh
cargo build --release --locked
python3 scripts/check_upstream.py ../rattle/rattle/tests
```

The script selects files ending in `src/lib.rt` under `programs/` and `prover/` with sizes strictly between 300 and 50,000 bytes. At the pinned revision this produced 86 files. It compares two identical copies, removes one specific postcondition in each of four temporary files and checks the exact list of findings.

| Example | Expected field after removing the clause |
| --- | --- |
| [second](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/programs/assuming/numbers/src/lib.rt) | `result` |
| [clear](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/programs/by_hand/borrows/src/lib.rt) | `target.new` |
| [replace](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/programs/families/store/src/lib.rt) | `result` |
| [keeps_key](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/prover/clones/claims/src/lib.rt) | `result.memo.key` |

## Observed results with v0.3.0

- 124 supported functions in 48 files, with 164 signatures skipped. Version 0.2.0 recognized 84 functions in the same sample.
- 54 unmentioned fields and 7 unknowns across 130 field/outcome pairs in the original files. This counts syntactic omissions, including intentional ones.
- Zero findings between identical copies. Exactly four regressions after the four controlled edits.

These fixtures test specific scanner behavior. They do not establish a general detection rate. The script does not compile the fixtures, verify proofs or identify defects in Anthropic’s code. The [booking examples](../examples/) and [integration tests](../tests/) exercise explicit branch comparisons separately.
