# Checking against Anthropic’s examples

## Omission comparison

Use a fresh build directory, stable Rust, Git history and Python 3.9 or later. Start at the project root and reuse an existing upstream clone if available. Build the three scanner versions against the same dependency artifacts. The comparison loads two complete analyses at a time.

```sh
git clone https://github.com/anthropics/rattle.git ../rattle
mkdir -p target/v13/release target/v14/release
git archive 666bfc1bd9aaa77bea813b2c33aa20043b533835 Cargo.toml Cargo.lock src | tar -x -C target/v13
git archive 5dcc5c5972a3d765c2b560ad912ebce6c04f02a6 Cargo.toml Cargo.lock src | tar -x -C target/v14
for name in v13 v14; do
  cargo build --release --locked --manifest-path "target/$name/Cargo.toml" --target-dir target/omission-bench
  cp target/omission-bench/release/rattle-cover target/omission-bench/release/librattle_cover.rlib "target/$name/release/"
done
cargo build --release --locked --target-dir target/omission-bench
python3 -B scripts/check_omissions.py ../rattle --current target/omission-bench/release \
  --report target/omission-triage.md --csv target/omission-triage.csv --shortlist target/omission-review.csv
cmp docs/omission-triage.md target/omission-triage.md
```

The [review](omission-triage.md) follows each v0.13 unknown that became unmentioned in v0.14. It checks the same fields, conditions, skips, tiers and suggestions against v0.15. The script verifies the Git inventory, two deliberate syntax failures and CLI evidence for every selected pair. The full CSV includes grouped context. The shorter file lists every pair with a supporting line. Four tentative clauses are tested only in memory. An unexpected label change fails the comparison.

## Pattern comparison

The [v0.14 comparison](pattern-coverage.md) uses v0.13, the [pattern-only commit](https://github.com/shbhmrzd/rattle-cover/commit/a98680a5bf9b0caae0f0d96847c9f33bef2c6f7a) and the complete v0.14 checkout. Use Git with the repository history available, Python 3.9 or later and the same stable Rust toolchain for all three builds. Run from the project root.

```sh
mkdir -p target/v13/release target/pattern-control/release target/v14
git archive 666bfc1bd9aaa77bea813b2c33aa20043b533835 Cargo.toml Cargo.lock src | tar -x -C target/v13
git archive a98680a5bf9b0caae0f0d96847c9f33bef2c6f7a Cargo.toml Cargo.lock src | tar -x -C target/pattern-control
for name in v13 pattern-control; do
  cargo build --release --locked --manifest-path "target/$name/Cargo.toml" --target-dir target/pattern-bench
  cp target/pattern-bench/release/rattle-cover target/pattern-bench/release/librattle_cover.rlib "target/$name/release/"
done
cargo clean --release --target-dir target/pattern-bench -p rattle-cover
git archive 5dcc5c5972a3d765c2b560ad912ebce6c04f02a6 Cargo.toml Cargo.lock src | tar -x -C target/v14
cargo build --release --locked --manifest-path target/v14/Cargo.toml --target-dir target/pattern-bench
python3 -B scripts/check_patterns.py ../rattle --current target/pattern-bench/release \
  --report target/pattern-coverage.md --csv target/pattern-coverage.csv
cmp docs/pattern-coverage.md target/pattern-coverage.md
```

Use a fresh benchmark directory when repeating the procedure. The two v0.14 builds share a version number. The clean step removes the project’s cached benchmark artifacts between builds and keeps their shared dependencies. The script matches the pinned Git tree without editing the Rattle checkout.

Each row links to an upstream declaration. The four new labels and `still_unknown` sum to `unknown_v013`. The `resolved_state` column counts the mutable state and IO subset. The script checks the intermediate result, compares the same field keys across builds and reconciles every declaration with independent command-line surveys.

## Callback comparison

The [v0.13 report](callback-coverage.md) compares v0.12 with two builds from the same pull request. The [first commit](https://github.com/shbhmrzd/rattle-cover/commit/e485686b93e41d15f47315f1c7d9529ef6c7776d) adds public re-exports. The final build adds higher-order resolution. Use a checkout with its Git history available, Python 3.9 or later and one stable Rust toolchain. The script reads the pinned revision directly from a sibling clone of Rattle.

```sh
# Reuse the upstream clone and target/v13 source snapshot above
mkdir -p target/v12-src/release target/export-control/release
git archive 1072bb99fd4af782785545b6535b9df386b9f96d Cargo.toml Cargo.lock src | tar -x -C target/v12-src
git archive e485686b93e41d15f47315f1c7d9529ef6c7776d Cargo.toml Cargo.lock src | tar -x -C target/export-control
for name in v12-src export-control; do
  cargo build --release --locked --manifest-path "target/$name/Cargo.toml" --target-dir target/bench
  cp target/bench/release/rattle-cover target/bench/release/librattle_cover.rlib "target/$name/release/"
done
cargo clean --release --target-dir target/bench -p rattle-cover
cargo build --release --locked --manifest-path target/v13/Cargo.toml --target-dir target/bench
python3 -B scripts/check_callbacks.py ../rattle \
  --report target/callback-coverage.md --csv target/callback-coverage.csv
cmp docs/callback-coverage.md target/callback-coverage.md
```

The shared build directory lets the Rust comparator link both versions against the same dependencies. The clean step discards just the project's build products in that directory because the intermediate and final crates have the same version. Use a fresh benchmark directory when repeating the whole procedure.

The comparison checks all three Git surveys, pairs the baseline library with each later library and rejects unexpected label changes. Each CSV row links to a declaration. The four classifications and `still_unknown` sum to `unknown_v012`. The `resolved_state` column counts the mutable and IO subset. The two syntax failures are expected upstream error tests.

## Guarded predicate comparison

The [v0.12 report](guard-coverage.md) tracks all 468,038 v0.11 unknowns by their original field paths and outcomes. Use Python 3.9 or later, Git and the same stable Rust toolchain for both builds. Run the following from the rattle-cover checkout with its Git history available.

```sh
# Reuse the upstream clone and v0.12 build above
mkdir -p target/v11-src
git archive 43210f71e71abf4a0e10ab06c6f896f61b421849 Cargo.toml Cargo.lock src | tar -x -C target/v11-src
cargo build --release --locked --manifest-path target/v11-src/Cargo.toml --target-dir target/bench
mkdir -p target/v11/release
cp target/bench/release/rattle-cover target/v11/release/
python3 -B scripts/check_guards.py ../rattle --baseline target/bench/release --current target/v12-src/release \
  --report target/guard-coverage.md --csv target/guard-coverage.csv
cmp docs/guard-coverage.md target/guard-coverage.md
```

The script checks both full CLI surveys against the Git inventory, including the two expected malformed fixtures. It then links both Rust libraries into a comparison program. The program loads a single snapshot, omits only those two invalid inputs and matches every file, declaration, outcome and field. Each change must reconcile with each version’s per-function evidence and state totals. The comparison checks prior equalities, preservation, selectors and recorded guards separately.

The CSV lists every declaration with an original or newly unknown pair. The four new labels plus `still_unknown` sum to `unknown_v011`. Add `new_unknown` to `still_unknown` for the current total. The `resolved_state` column counts recovered mutable-state and IO pairs within the four labels. Sort by `conditional` to inspect assumptions or by `still_unknown` to prioritize future work.

## Whole-record comparison

The [v0.11 report](predicate-coverage.md) compares the same 610,067 unknown pairs on the pinned upstream revision. Use Python 3.9 or later, Git and stable Rust. From this repository, run the following with a sibling clone of Rattle.

```sh
# Reuse the upstream clone and v0.11 build from the guarded predicate comparison
cargo install --locked --git https://github.com/shbhmrzd/rattle-cover.git \
  --rev a58a4e9509ad8f46819d92941e568867e35b1f08 --root target/v10 rattle-cover
python3 -B scripts/check_predicates.py ../rattle --baseline target/v10/bin/rattle-cover \
  --binary target/v11/release/rattle-cover --report target/predicate-coverage.md --csv target/predicate-coverage.csv
cmp docs/predicate-coverage.md target/predicate-coverage.md
```

The script reads Git blobs and checks both inventories, including the two expected malformed inputs. It requires identical analyzed and skipped declarations. For each matched function, the original unknown count must equal the three transition counts plus the remaining unknowns. Referenced, conditional, unmentioned and mutable-state counts are checked separately. The CSV includes every function with an original unknown. Sort by `unknown_v011` to find large unresolved records, or filter `preserved` for explicit frame conditions.

## Mutable state comparison

The [v0.10 comparison](mutable-coverage.md) uses Python 3.9 or later and the same upstream Git revision for both binaries. From the rattle-cover checkout, use a sibling Rattle clone containing the commit.

```sh
# Reuse the upstream clone and v0.10 binary from the whole-record comparison
cargo install --locked --git https://github.com/shbhmrzd/rattle-cover.git \
  --rev 0bd465f79ddf0a99190d67bbe6faa4f45e676c16 --root target/v09 rattle-cover
python3 -B scripts/check_mutable.py ../rattle --baseline target/v09/bin/rattle-cover \
  --binary target/v10/bin/rattle-cover --report target/mutable-coverage.md --csv target/mutable-coverage.csv
cmp docs/mutable-coverage.md target/mutable-coverage.md
```

Each CSV row identifies one of the original 10,541 skips. Filter `status` to `skipped` to review the remaining reasons, or look for analyzed rows where `postcondition` is true and `state_referenced` is zero. Blank counts indicate a skipped declaration. The script checks both source inventories, the two expected failures, per-file totals and exact declaration matches. Regression tests separately exercise link-only changes and ambiguous module contexts.

## Repository survey

The [v0.9 report](repository-coverage.md) covers all tracked `.rt` paths. Use Python 3.9 or later and a local Git clone containing the pinned commit. The script reads committed blobs, so the upstream working tree can stay on any branch.

```sh
# Reuse the clone and v0.9 binary from the comparison above
python3 scripts/survey_upstream.py ../rattle --binary target/v09/bin/rattle-cover \
  --report target/repository-coverage.md
cmp docs/repository-coverage.md target/repository-coverage.md
```

The script runs four surveys, checks paths and symlink destinations against Git, checks both error fixtures against their expected diagnostics and verifies per-file counts and totals. Each survey must return a partial report with exactly those two failures. A new failure or a missing source stops reproduction. No Rattle compiler, Bazel build or proof run is involved.

## Compatibility sample

The scanner was tested with a subset of [Rattle’s initial release](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests). The compatibility check uses a local copy of `rattle/tests`, Python 3.9 or later and the release build. It writes temporary copies and never edits the upstream checkout.

```sh
cargo build --release --locked
cargo install --locked --git https://github.com/shbhmrzd/rattle-cover.git \
  --rev 0aed6a2413927218622068d2db5399bb7e7c379b --root target/baseline rattle-cover
cargo install --locked --git https://github.com/shbhmrzd/rattle-cover.git \
  --rev 33bc0e8c92a2e3b4aea0e7dca80c62d452342e40 --root target/v04 rattle-cover
cargo install --locked --git https://github.com/shbhmrzd/rattle-cover.git \
  --rev 4f03202f8a573e6b6d9697e66793ab3beb5d651a --root target/v07 rattle-cover
python3 scripts/check_upstream.py ../rattle/rattle/tests \
  --v07 target/v07/bin/rattle-cover --with-specs \
  --baseline target/baseline/bin/rattle-cover --v04 target/v04/bin/rattle-cover \
  --report target/coverage.md --abstract-report target/abstract-coverage.md --with-modules
cmp docs/coverage.md target/coverage.md
cmp docs/abstract-coverage.md target/abstract-coverage.md
```

The script selects files ending in `src/lib.rt` under `programs/` and `prover/` with sizes strictly between 300 and 50,000 bytes. At the pinned revision this produced 86 files. It compares two identical copies, removes eight specific postconditions from temporary copies and checks the exact list of findings. For a quick check without historical builds, run `python3 scripts/check_upstream.py ../rattle/rattle/tests` after building the current release.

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

## Rechecking the ten unknowns

Use the v0.7 binary installed above and the pinned upstream checkout. For this comparison alone, the v0.3 and v0.4 builds can be omitted.

```sh
python3 scripts/check_upstream.py ../rattle/rattle/tests \
  --v07 target/v07/bin/rattle-cover --with-specs
```

The first pass matches the ten unknown pairs on identical source bytes. It verifies each field, the guard counts, and the full raw report outside the eight expected changes. Historical reports use the older binary so the original measurements stay reproducible. The second pass adds only `prover/derives/rings/specs/Lib.antt` to a temporary snapshot. It checks both field labels in `bud`, the helper location, the absence of changes to other functions and the forward and reverse diffs for one candidate clause. See the [per-field results](unknowns.md).

## Rechecking the eight review cases

Build the current release binary and use the same pinned upstream tests as above. The historical binary fixes the review set before the new assessments are checked.

```sh
cargo build --release --locked
cargo install --locked --git https://github.com/shbhmrzd/rattle-cover.git \
  --rev a605cefd70cf2a2ae08bc690e1900bb5cd21b7e6 --root target/v06 rattle-cover
python3 scripts/check_upstream.py ../rattle/rattle/tests \
  --v06 target/v06/bin/rattle-cover --triage-report target/triage.md
cmp docs/triage.md target/triage.md
```

The script accounts for the eight changed unknown labels and checks every original triage row, including paths, fields, reasons and tiers. It checks all [eight assessments](review.md), inserts the three new suggestions into separate temporary copies, verifies the exact evidence changes and reverses the diff. It also rechecks the original three preservation candidates independently. The script never compiles Rattle or runs a proof.

## Reviewing omissions

The [v0.6 review](triage.md) matches all 131 raw omissions by file, function, declaration line, outcome line, condition and field. Of 113 affected functions, 106 have no explicit return postcondition. They account for 123 omissions. The 10 unknown pairs stay outside the ranking.

**Three candidate preservation clauses** follow from two small bodies. `Pair::raise` can assign `high` while leaving `low` and `note` alone. `clear` sets `link.value` to zero and never names `link.next`. Only `clear` already promises a final value. If callers rely on those siblings staying unchanged, an explicit equality would document it. Adding the three suggestions to temporary copies moved just those fields from `unmentioned` to `preserved`, leaving 128 omissions, 276 functions and 10 unknowns. This is a scanner experiment. No Rattle proof or upstream edit was made.

**Eight more omissions need context.** The following observations come from reading the examples linked in the [review table](triage.md#review-8).

| Function | Field | Why a blanket preservation or equality promise would be risky |
| --- | --- | --- |
| `Pair::raise` | `self.new.high` | The assignment depends on a key comparison. A useful contract would describe that choice. |
| `twice` | `result.first.byte` | The `Seven` invariant already constrains the byte. An extra clause could duplicate the invariant. |
| `keeps_key` | `result.memo.hits` | The custom clone resets the hit count. Promising preservation would conflict with that behavior. |
| `keeps_key` | `result.size` | The derived clone copies the size. The written guarantee focuses on the key. Check whether size belongs in that interface. |
| `greet` | `result` | The clause describes an IO event. A return guarantee is a separate decision. |
| `any_suit` | `result` | The named trait member describes the implementation independently of the instance. |
| `last_piece` | `shape.new` | Splitting can change the shape. The bound applies to the returned piece. |
| `checked` | `result` | The postcondition concerns a nonzero scale factor. The numerical result needs its own specification. |

**120 backlog items** lack an explicit return postcondition and a direct lead for that field. No ground truth establishes how many are intentional. The ranking shortens the initial reading list to 11 and makes no estimate of precision.

**Deletion check.** After removing the eight clauses listed above, all eight missing references landed in the backlog when scanning the edited snapshot alone. Comparing the two snapshots found all eight regressions. A change review needs the baseline even when the priority count is zero.

To repeat the review after building the release binary, run the following from the repository root. Omit the historical install and `--v05` argument to check just the current scanner and the three temporary edits.

```sh
cargo install --locked --git https://github.com/shbhmrzd/rattle-cover.git \
  --rev aea8662650829ab26cb1756c6b189e6e1e18369a --root target/v05 rattle-cover
python3 scripts/check_upstream.py ../rattle/rattle/tests \
  --v05 target/v05/bin/rattle-cover --triage-report target/triage.md
cmp docs/triage.md target/triage.md
```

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

- [Point::by_triple and Point::by_rule](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/prover/clause_names/src/lib.rt#L21) relate the entire returned point to a quantified variable. v0.5 left both `result.x` fields unknown. v0.8 recognizes the quantified equalities.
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

These results need the build metadata and leave the historical [42-signature report](abstract-coverage.md) unchanged. The two quantified postconditions are resolved independently by v0.8, even without the build files.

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
