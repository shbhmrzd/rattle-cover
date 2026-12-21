# rattle-cover

**Which fields did this change stop promising to preserve?** Review a [Rattle](https://github.com/anthropics/rattle) contract by outcome, compare two versions and catch newly missing guarantees in pull requests.

A rejected reservation should leave the booking untouched. Suppose the rejection clause changes from `self.new ≡ self.old` to `self.new.slot ≡ self.old.slot`. The slot is still protected by an explicit equality. The owner has disappeared from that outcome.

```text
[regression] examples/state.rt:11  Booking::reserve  result ≡ false
  self.new.owner (preserved → unmentioned) · no explicit reference on this outcome
```

The [before](examples/state_fixed.rt) and [after](examples/state.rt) files have the same implementation. This scanner reviews the written contract. It never executes the program, runs the prover or determines whether the implementation is correct.

## Install and try it

Use current stable Rust, Cargo and Git. The first build needs access to dependencies. No Rattle toolchain is required.

```sh
cargo install --locked --git https://github.com/shbhmrzd/rattle-cover.git --branch main rattle-cover
rattle-cover --version
```

To reproduce the example from source, run the following commands.

```sh
git clone https://github.com/shbhmrzd/rattle-cover.git
cd rattle-cover
cargo run --locked -- diff examples/state_fixed.rt examples/state.rt
cargo run --locked -- analyze examples --gaps-only
```

## Which omissions deserve a closer look?

[Emptying a cart](examples/cart/src/lib.rt) sets its quantity to zero. The [contract](examples/cart/specs/Lib.antt) preserves the owner. If callers rely on an empty cart, consider adding `ensures { cart.new.quantity ≡ 0 }`.

```sh
rattle-cover survey examples/cart --specs --omissions
rattle-cover survey --git HEAD --bazel --specs --omissions --json > omissions.json
```

The first command points to the assignment on line 10. Run the second inside a Rattle repository for every omission exposed by predicate expansion. Text shows candidate exit effects and groups other signals. JSON keeps each field, outcome, signal and any supporting line. [Read the rules and limits](docs/analysis.md#predicate-omissions).

On the pinned upstream tree, v0.15 narrowed [36,630 newly visible omissions](docs/omission-triage.md) to **four candidate guarantees** and 38 other pairs with a visible assignment, possible collection edit or mutable borrow. Helpers and aliases can still affect the remaining fields. The candidates require human review. The raw gap counts and CI policies stay unchanged.

## Review a pattern match

The [counter example](examples/counter/src/lib.rt) takes an optional value. Its [predicate](examples/counter/specs/Lib.antt) copies the entire counter when there is no request. When a value is supplied, it preserves the owner and sets the value.

```sh
rattle-cover analyze examples/counter --specs
```

```text
    c.new.limit    conditional
      when requested matches none
    c.new.owner    conditional
      when requested matches none
      when requested matches some
```

The limit has a guarantee only in the `none` case. Removing the owner guarantee from the `some` case triggers a regression in `diff --git --specs` even though the other case still mentions the owner.

On the pinned upstream revision, v0.14 classified **84,303 of 328,667 unknown pairs (25.6%)**. Of these, 47,673 have positive evidence and 36,630 have no detected reference. See the [comparison](docs/pattern-coverage.md) and [resolution rules](docs/analysis.md#pattern-matching-and-constructor-payloads).

## Follow an applied lambda

The [wallet contract](examples/wallet/src/lib.rt) passes a lambda to [`Check`](examples/wallet/specs/Lib.antt). Which guarantees survive the call?

```sh
rattle-cover analyze examples/wallet --specs
```

```text
    w.new.balance  mentioned
    w.new.limit    unmentioned
    w.new.owner    preserved
```

The lambda compares the owner with its old value and calls `Empty` on the final wallet. That predicate reads the balance. Neither mentions the limit. Without `--specs` all three fields are unknown. Change the definition of `Empty` and `diff --git` can flag its unchanged caller.

On the pinned Rattle checkout, v0.13 classified **65,987 of 394,654 unknown pairs (16.7%)**. Public re-exports alone accounted for 59,550. The complete resolver added 6,437 more on net. See the [comparison](docs/callback-coverage.md) and [supported callback forms](docs/analysis.md#higher-order-predicates-and-lambdas).

## Check a guarded predicate

The [queue example](examples/queue/src/lib.rt) promises `specs.Clears q.old q.new`. Its [definition](examples/queue/specs/Lib.antt) inherits both arguments from an anonymous module. It preserves the owner on every return. Its constraint on the new count and limit depends on whether the old queue was valid.

```sh
cargo run --locked -- analyze examples/queue --specs
```

```text
q.new.count    conditional
  when Valid q.old
q.new.limit    conditional
  when Valid q.old
q.new.owner    preserved
```

On the pinned Rattle checkout, v0.12 reclassified **73,384 of 468,038 unknown pairs (15.7%)**. Of those, 4,752 have conditional evidence. No previously classified pair became unknown. See [how module arguments and guards work](docs/analysis.md#parameterized-modules-and-guards) and the [field-by-field comparison](docs/guard-coverage.md).

## Follow a whole-record predicate

The [ledger contract](examples/ledger/src/lib.rt) says `ensures { specs.Cleared book.old book.new }`. Which fields can a caller rely on? Run the scanner on the crate so it can read the [predicate definition](examples/ledger/specs/Lib.antt).

```sh
cargo run --locked -- analyze examples/ledger --specs
```

```text
book.new.balance mentioned
book.new.id      preserved
book.new.owner   unmentioned
```

The predicate sets a condition on the balance and preserves the ID. The implementation leaves the owner alone, but the contract makes no such promise. Without `--specs`, all three fields stay unknown. Add `--bazel` to [follow explicitly imported predicates](docs/analysis.md#whole-record-predicates).

On the [pinned Rattle repository](docs/predicate-coverage.md), v0.11 reclassified **142,029 of 610,067 unknown pairs (23.3%)**. Of those, 17,538 are preserved, 31,285 are mentioned and 93,206 have no detected reference. These are syntactic observations. Review the contract before treating an omission as a problem.

## Inspect mutable state

v0.10 analyzes **10,346 of the 10,541 signatures** previously skipped for unsupported mutable types or models. In [the matched comparison](docs/mutable-coverage.md), 5,200 have a recognized postcondition and 2,226 explicitly reference final state or IO. See [what the scanner can resolve](docs/analysis.md#mutable-state-resolution).

Try `rattle-cover analyze examples/cache.rt`. The cache promises to preserve its map. Its hit counter is unmentioned. The scanner treats the map as one logical value, so it can check the counter independently.

## Survey a whole repository

On the same upstream revision, the scanner now analyzes **62,192 of 68,558 encountered signatures**. Another 10,339 named `fn` patterns fall outside its scope. The [v0.9 survey](docs/repository-coverage.md) provides the baseline.

```sh
rattle-cover survey ../rattle --bazel --specs
# From inside the repository being surveyed
rattle-cover survey --git HEAD --bazel --specs --json --signatures > survey.json
```

Use `survey` to find the files and types that limit coverage. It continues past individual syntax errors and exits **1** when the report is partial. Both failures in the upstream survey are intentional error fixtures. Use `analyze` or `diff` for strict review of a smaller scope. [Read the counts and exit codes](docs/analysis.md#repository-survey).

## Investigate unknowns

v0.8 classified **8 of the 10 previously unknown pairs** on the same 86 upstream files. A separate run with one matching spec file classified the last two, revealing one additional omission. See the [ten-case breakdown](docs/unknowns.md).

Try the [meter example](examples/meter/src/lib.rt). The contract promises one unit. Without the [helper definition](examples/meter/specs/Lib.antt), either field could contribute to that calculation.

```sh
cargo run --locked -- analyze examples/meter
cargo run --locked -- analyze examples/meter --specs
```

With `--specs`, the scanner sees the helper read `result.units` and ignore `result.reading`. If callers rely on the original reading, consider `ensures { result.reading ≡ reading }`.

Use `--specs` on a crate or workspace directory containing both `src/lib.rt` and `specs/Lib.antt`. It also works with `diff --git`. The scanner reads [pattern helpers](docs/analysis.md#local-spec-helpers) and [record predicates](docs/analysis.md#whole-record-predicates) without executing them.

## Decide which omissions to review first

For a project with many unspecified outputs, start with a short list.

```sh
cargo run --locked -- analyze examples/state.rt --triage
```

```text
1 raw gaps | Priority 1 | Review 0 | Backlog 0

[priority] examples/state.rt:11  Booking::reserve  result ≡ false
  self.new.owner · Another outcome mentions this field
```

The acceptance clause mentions the owner. Should rejection promise to preserve it? When the body assigns one field and leaves a sibling unused, the scanner can also suggest a preservation clause for that sibling. Check the intended behavior before adding it.

On [86 upstream files](docs/triage.md), v0.6 found **3 preservation candidates** in two functions, **8 omissions needing context** and **120 backlog items**. The text view lists the first 11. Add `--json` to see all 131 with [reasons](docs/analysis.md#ranking-omissions). A low rank can still hide a real omission.

Use `--fail-on-priority` to exit 1 for priority items alone. For a pull request, keep using `diff --fail-on regression`. A snapshot can lose the last guarantee for a function without showing any priority items. [See the deletion experiment](docs/validation.md#reviewing-omissions).

## Read a candidate clause

v0.7 takes a closer look at the [eight review cases](docs/review.md). Three have candidate clauses, two have explanations for the omission, and three still need the author's judgment. The counts and exit policies from v0.6 stay visible.

In [the quota example](examples/review.rt), `extend` accepts a higher limit and ignores a lower one. Its contract protects current usage. Run the following to inspect the missing limit guarantee.

```sh
cargo run --locked -- analyze examples/review.rt --triage
```

```text
Candidate (line 11) · A single guarded assignment can keep the old value or take the argument.
If required by callers, consider `ensures { (q.new.limit ≡ q.old.limit) ⊎ (q.new.limit ≡ requested) }`
```

The clause rules out an unrelated third limit. It leaves open when to accept the request. A caller relying on a nondecreasing quota would need a stronger promise. The tool leaves the source untouched.

## Review a logical value

In [the timer example](examples/logical.rt), a `Timer` stores minutes and seconds. Its `Model` presents a single elapsed time to callers. The `reset` contract promises zero on success. When the timer is disabled, the implementation leaves it untouched. Does the contract promise that too?

```sh
cargo run --locked -- analyze examples/logical.rt --gaps-only
```

```text
examples/logical.rt:37  reset  result ≡ false  t.new unmentioned (Model only)
```

If preserving elapsed time is required, add `ensures unchanged { result ≡ false → t.new ≡ t.old }`. This still allows changes to the stored representation as long as the logical value stays the same.

Run without `--gaps-only` to see the other two functions. The `blank` specification gives an equality on the returned timer. The `start` contract mentions the returned `impl Gauge` through its reading. The scanner does not inspect the hidden implementation.

**v0.5 analyzed 40 of the 42 signatures targeted after v0.4.** Of those, 38 yielded a reference or omission. Two returned only unknowns. Two more signatures still require external types. See the [42-entry report](docs/abstract-coverage.md) and [reproduction steps](docs/validation.md).

## Track generic fields across files

In [this example](examples/modules/lib.rt), `Booking` is an alias for `Slot<Ticket>`. Both structs live in [types.rt](examples/modules/types.rt). On rejection the contract keeps the ticket ID and the slot version, but leaves the owner unspecified.

```sh
cargo run --locked -- analyze examples/modules --gaps-only
```

```text
examples/modules/lib.rt:9  reserve  result ≡ false  b.new.item.owner unmentioned
```

Scan the project directory to resolve sibling modules. Git comparisons also recheck unchanged contracts when their types change. If a type parameter remains abstract, the report marks its path as a **whole value**. That check can find a missing reference to the value but cannot inspect its internal fields.

On 86 upstream files, v0.4 analyzed 220 functions, including 75 of the 164 entries that v0.3 skipped. See the [per-signature breakdown](docs/coverage.md) and the [separate cross-file experiment](docs/validation.md#cross-file-check).

## Follow local dependencies across crates

Run from the Bazel workspace root to resolve a return type imported from another Rattle crate. For example, a function returning `low::Ticket` can be checked against the fields in the `low` library when its build rule declares that dependency.

```sh
rattle-cover analyze . --bazel --gaps-only
rattle-cover diff --git HEAD^ HEAD --bazel --fail-on regression
```

The scanner reads literal local dependency lists from `BUILD.bazel`. It never executes build files or downloads dependencies. Git mode checks both complete snapshots so it can catch a changed dependency even if the caller's source is unchanged. See [supported build rules](docs/analysis.md#local-bazel-dependencies) and [the upstream experiment](docs/validation.md#cross-crate-check).

## Review a change

From a Rattle project with the base and head commits available locally, compare the branch with its merge base. An existing omission on an unchanged field will stay quiet.

```sh
base=$(git merge-base origin/main HEAD)
rattle-cover diff --git "$base" HEAD --fail-on regression
```

| Goal | Command |
| --- | --- |
| Inspect a function and each explicit outcome | `rattle-cover analyze src/lib.rt` |
| Locate missing fields across a project | `rattle-cover analyze . --gaps-only` |
| Rank every omission with its reason | `rattle-cover analyze . --triage --json` |
| Require zero unmentioned fields | `rattle-cover analyze src --fail-on-gap` |
| Compare two files without Git | `rattle-cover diff before.rt after.rt` |
| Compare two directory snapshots | `rattle-cover diff old/ new/ --json` |
| Prepare a Markdown review | `rattle-cover diff --git HEAD^ HEAD --markdown` |

[Set up GitHub Actions](docs/github-actions.md) to put the report in the job summary. The action defaults to reporting only. It needs read access to the checkout and does not post PR comments.

### Choose what fails CI

| Diff policy | Fails on |
| --- | --- |
| `--fail-on never` (default) | Only input or analysis errors |
| `--fail-on regression` | A new unmentioned field, lost preservation, a weakened equality, an unconditional reference becoming conditional, or a previously recorded guard disappearing |
| `--fail-on review` | All regressions plus uncertain changes such as a deleted outcome, removed function or an edited predicate with identical field labels |

Exit code **0** means the selected policy passed, **1** means a finding met the threshold and **2** means an input or analysis error. Without `--bazel` or `--specs`, a Git diff with no changed `.rt` files succeeds. A nonempty comparison with no supported functions on either side exits 2. Check the skipped and unknown counts before relying on a report.

## How it works

For each supported function, the scanner collects result fields and the final state of mutable arguments. It groups explicit postconditions by outcome and applies unconditional constraints to every group. When a `spec` contains multiple supported triples, the scanner keeps their postconditions separate. Reading `x.old` alone says nothing about `x.new`. The [Rattle reference](https://github.com/anthropics/rattle/blob/main/rattle/docs/REFERENCE.md) explains these values.

| Label | What the scanner found |
| --- | --- |
| `selector` | The field selects an outcome, as in `result.ok ≡ true`. |
| `preserved` | A mutable field or parent record equals its own old value, including a field copied unchanged by a supported record update. |
| `equality` | A field is equated to an expression without other recognized outputs, directly or via a supported quantified equality. |
| `mentioned` | The field appears in a recognized clause, for example a bound. |
| `conditional` | A guard limits the reference. Check the listed conditions before relying on it. |
| `unknown` | An opaque or unsupported expression may refer to the field. |
| `unmentioned` | No explicit reference was found on this outcome. Check whether the omission is intentional. |

**A passing report is not a proof.** A field can be mentioned in a weak condition. An indirect predicate can express a valid guarantee that the scanner cannot read. Only written outcomes are compared. Keep compiler checks and human review in the workflow.

See [analysis scope and output formats](docs/analysis.md) and [repeatable checks with upstream examples](docs/validation.md). For background, see the community discussions on [verification coverage](https://github.com/anthropics/rattle/issues/355) and [missing state guarantees](https://github.com/anthropics/rattle/issues/369).

## Contributing

For a new rule, include a small example that should trigger it and a similar case that should stay quiet. Run these checks before opening a pull request.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Independent community project under [Apache 2.0](LICENSE). Anthropic publishes Rattle as a research preview.
