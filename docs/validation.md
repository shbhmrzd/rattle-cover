# Checking against Anthropic’s examples

The scanner was tested with a subset of [Rattle’s initial release](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests). The compatibility check uses a local copy of `rattle/tests`, Python 3.9 or later and the release build. It writes temporary copies and never edits the upstream checkout.

```sh
cargo build --release --locked
cargo install --locked --git https://github.com/shbhmrzd/rattle-cover.git \
  --rev 0aed6a2413927218622068d2db5399bb7e7c379b --root target/baseline rattle-cover
cargo install --locked --git https://github.com/shbhmrzd/rattle-cover.git \
  --rev 33bc0e8c92a2e3b4aea0e7dca80c62d452342e40 --root target/v04 rattle-cover
python3 scripts/check_upstream.py ../rattle/rattle/tests \
  --baseline target/baseline/bin/rattle-cover --v04 target/v04/bin/rattle-cover \
  --report target/coverage.md --abstract-report target/abstract-coverage.md --with-modules
cmp docs/coverage.md target/coverage.md
cmp docs/abstract-coverage.md target/abstract-coverage.md
```

The script selects files ending in `src/lib.rt` under `programs/` and `prover/` with sizes strictly between 300 and 50,000 bytes. At the pinned revision this produced 86 files. It compares two identical copies, removes eight specific postconditions from temporary copies and checks the exact list of findings. For a quick check without historical builds, run `python3 scripts/check_upstream.py ../rattle/rattle/tests` after building v0.5.

| Example | Expected field after removing the clause |
| --- | --- |
| [second](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/programs/assuming/numbers/src/lib.rt) | `result` |
| [clear](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/programs/by_hand/borrows/src/lib.rt) | `target.new` |
| [replace](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/programs/families/store/src/lib.rt) | `result` |
| [keeps_key](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/prover/clones/claims/src/lib.rt) | `result.memo.key` |
| [twelve](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/prover/given/packed/src/lib.rt) | `result` on a const-generic model |
| [worth](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/programs/impl_trait/cards/src/lib.rt) | `result` on an opaque return |
| [quiet](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/programs/by_hand/clauses/src/lib.rt) | `result` inside a delegated spec |
| [greet](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/programs/by_hand/clauses/src/lib.rt) | `io.new` for the final log |

## Matched results with v0.5.0

The [42-entry report](abstract-coverage.md) comes from the intersection of the v0.3 and v0.4 skip lists. We excluded the 45 entries that v0.4 reported as having no supported result or mutable parameter. The two retired function pointers already fell outside the intersection. The script fixes this group **before** looking at v0.5 results and matches file, declaration line and qualified name. It fails if any of the 220 previously supported functions disappear or change their branch evidence.

| What v0.5 found in the 42 targeted functions | Count |
| --- | ---: |
| Explicit references on every tracked output | 9 |
| Both references and omissions | 2 |
| Only omissions | 27 |
| Only unknowns | 2 |
| Unresolved imports | 2 |

This gives **40/42 analyzed (95.2%)** and **38/42 with a reference or omission (90.5%)**. The 40 include 19 `impl Trait` results, eight `Model` and five `Owns` uses, three specification forms, three standard library wrappers, a mutable trait object and an IO contract. A missing reference can be intentional. In particular, the scanner cannot infer the behavior of a returned closure or iterator.

- [Point::by_triple and Point::by_rule](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/prover/clause_names/src/lib.rt#L21) relate the entire returned point to a quantified variable. The scanner reads both postconditions and reports `result.x` as unknown.
- [ticket](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/programs/destructors/layers/mid/src/lib.rt#L10) imports `low::Ticket`. [of_another_crate](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/prover/imported_variants/src/lib.rt#L21) imports `spec_names::Shape`. The sample supplies no dependency mapping between crates. Guessing by a shared type name could assign an unrelated layout.

On the same 86 files v0.5 analyzed **276 functions**. These comprise the original 220, the 40 targeted functions and 16 other signatures first encountered in v0.4. The 52 skips consist of 49 signatures with no supported output, one raw memory contract and the two unresolved imports. There were 323 field/outcome pairs, including 131 unmentioned and 10 unknown. All eight controlled omissions produced the expected regressions and identical copies produced no findings.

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

## Cross-crate check

The original 86-file snapshot omits build metadata. To check cross-crate resolution separately, run the following command against the pinned upstream checkout.

```sh
python3 scripts/check_upstream.py ../rattle/rattle/tests --with-bazel
```

The script keeps the same 86 source files, adds the original `BUILD.bazel` files for the two consumers and their two libraries, and compares the same workspace with and without `--bazel`. The number of supported functions rises from 276 to 278. All 276 existing reports are identical.

- `ticket` returns `low::Ticket`, a tuple struct. The scanner finds `result.field-0` unmentioned.
- `of_another_crate` returns `spec_names::Shape`. The contract equates the whole enum value to a constructor. Its variant payloads remain outside the analysis.

These results need the build metadata and leave the historical [42-signature report](abstract-coverage.md) unchanged. The two previously unknown quantified postconditions remain unknown.

## Cross-file check

With `--with-modules`, the script adds the 11 sibling `.rt` files from the selected source directories. It scans the same 97 files twice, once with each file in a separate directory and once with the original layout. v0.5 supported 308 functions in isolation and 310 with module resolution. v0.4 supported 248 and 250 respectively. Neither version lost any functions when the files were linked.

- [clone_node](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/prover/derives/indexes/src/claims.rt#L27) imports `Node` from [lib.rt](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/prover/derives/indexes/src/lib.rt#L19). Its postcondition equates `result.value` to the input value. The scanner follows `Id<Node>` to find `result.parent.index` unmentioned.
- [clone_point](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/prover/derives/indexes/src/claims.rt#L63) has an equality on `result.weight`. Its `result.arrow.to.index` path is unmentioned.

These two functions live in a sibling file outside the original sample. Neither counts toward the 75 recovered entries.

## Observed results with v0.3.0

- 124 supported functions in 48 files, with 164 signatures skipped. Version 0.2.0 recognized 84 functions in the same sample.
- 54 unmentioned fields and 7 unknowns across 130 field/outcome pairs in the original files. This counts syntactic omissions, including intentional ones.
- Zero findings between identical copies. Exactly four regressions after the four controlled edits.

These fixtures test specific scanner behavior. They do not establish a general detection rate. The script does not compile the fixtures, verify proofs or identify defects in Anthropic’s code. The [booking examples](../examples/) and [integration tests](../tests/) exercise explicit branch comparisons separately.
