# rattle-cover

Find return values and mutable fields that disappear from a [Rattle](https://github.com/anthropics/rattle) contract on one outcome. A small, unofficial Rust CLI for reviewing explicit `ensures` clauses.

Consider a booking request that returns a slot, an owner and a status. On success, the contract specifies the new owner. On rejection, it says the slot stays the same. **What happens to the previous owner?**

```rust
ensures accepted { result.2 ≡ 1 → (result.0 ≡ slot) × (result.1 ≡ id) }
ensures rejected { result.2 ≡ 0 → result.0 ≡ slot }
```

All three fields appear somewhere in the contract. A review by outcome spots the missing promise.

```text
examples/booking.rt:4  reserve
  result.2 ≡ 0 (line 7)
    result.0       equality
    result.1       unmentioned
    result.2       selector
  result.2 ≡ 1 (line 6)
    result.0       equality
    result.1       equality
    result.2       selector
```

[Compare the example](examples/booking.rt) with [the corrected contract](examples/booking_fixed.rt). The implementation stays the same. The rejection clause adds `result.1 ≡ owner`.

## Mutable state in v0.2

For a mutable reference, [Rattle’s reference](https://github.com/anthropics/rattle/blob/main/rattle/docs/REFERENCE.md) uses `x.old` for the original value and `x.new` for the value when the borrow ends. Reading the old owner alone makes no promise about the new owner.

In [the mutable booking example](examples/state.rt), `reserve(&mut self, id: u64) -> bool` leaves one field unspecified on rejection. Run `cargo run --locked -- analyze examples/state.rt --fail-on-gap` to reproduce the finding and exit code 1.

```text
examples/state.rt:9  Booking::reserve
  result ≡ false (line 11)
    result         selector
    self.new.owner unmentioned
    self.new.slot  preserved
```

[The corrected example](examples/state_fixed.rt) uses `self.new ≡ self.old` on rejection. That explicit equality covers both fields. An equality between different fields, such as `s.new.owner ≡ s.old.slot`, does not count as preservation.

## Try it

Use a current stable Rust toolchain with Cargo. The first build downloads the dependencies in Cargo.lock. No Rattle compiler is required.

```sh
git clone https://github.com/shbhmrzd/rattle-cover.git
cd rattle-cover
cargo run --locked -- analyze examples/booking.rt
cargo run --locked -- analyze examples/booking_fixed.rt --fail-on-gap
cargo run --locked -- analyze examples/state_fixed.rt --fail-on-gap
cargo run --locked -- analyze examples --json
```

To install the CLI locally, run `cargo install --locked --path .`. Then run `rattle-cover analyze [PATH] [--json] [--fail-on-gap]`. With no path, it scans the current directory. Directories are searched recursively for `.rt` files, skipping symlinks, `.git` and `target`. The analyzer reads source locally and never executes the scanned program.

| Exit | Meaning |
| --- | --- |
| 0 | Review completed. Findings are informational by default. |
| 1 | With `--fail-on-gap`, at least one field was unmentioned on a reviewed outcome. |
| 2 | Invalid invocation, unreadable input, detected parsing error, no files or no supported functions. |

JSON schema version 2 adds mutable field paths, qualified method names and the `preserved` label. It includes a summary and a list of files, functions, branches and field labels. Counts refer to field and branch pairs. Inspect unknowns and skipped functions separately. They do not trigger exit 1.

## What the labels mean

| Label | Evidence in the written contract |
| --- | --- |
| `selector` | This field selects the outcome, such as `result.2 ≡ 0`. |
| `preserved` | A field, a parent record or the whole mutable value is explicitly equated to its own old value. |
| `equality` | A direct equality relates a field to an expression without other recognized outputs. |
| `mentioned` | The field appears in a recognized clause, for example a bound. |
| `unknown` | An opaque or unsupported expression may refer to the field. |
| `unmentioned` | No explicit reference was found for this outcome. Review whether one is intended. |

The strongest recognized label in the table wins, from top to bottom. An equality can be weak, a field may be intentionally unspecified, and an indirect condition may provide the intended guarantee. **This tool does no formal verification.** The examples are scanner fixtures and have not been compiled with Rattle.

## Scope and limits

- The scanner reads top-level functions and direct `impl Name` methods for local named structs. It tracks return values, `&mut` parameters and `&mut self` even when a function returns no value. Reports include all supported fields, regardless of which ones the implementation writes.
- Supported shapes include integers, booleans, flat tuples of 2–12 primitives, and named structs with primitive or nested named fields declared in the same file. Ghost invariants are excluded. Unknown layouts, generic signatures and recognized custom `Model` or `Owns` outputs cause the function to be skipped. Inline modules, trait impls and other nested items are outside the scan and skipped counts.
- Explicit conditions such as `result.ok ≡ true → ...` and `state.new.status ≡ 0 → ...` select outcomes. Repeated guards are grouped and unconditional clauses apply across outcomes. The scanner does not infer missing branches, prove that conditions cover all inputs or follow execution paths.
- Opaque references to an entire record may leave its fields unknown. Macros, aliases, imported models and external predicates are not resolved. Use spaced operators. This token-based analysis can miss cases or produce false positives. Run the Rattle compiler separately.

## Examples from upstream

Two useful checks in a separate [Anthropic Rattle checkout](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests) are shown below. Both commands only read the files.

```sh
cargo run --locked -- analyze ../rattle/rattle/tests/prover/clones/claims/src/lib.rt
cargo run --locked -- analyze ../rattle/rattle/tests/programs/by_hand/borrows/src/lib.rt
```

In `keeps_key`, the contract explicitly equates `result.memo.key` and leaves `result.memo.hits` and `result.size` unmentioned. In `clear`, the argument’s `target.new` has an explicit equality. These are observations about the intended scope of the examples. They do not imply defects in Rattle.

## Contributing

Small examples with an expected report are especially useful. For a new rule, include a case that should trigger it and a near miss that should stay quiet. Run the same checks as CI before opening a pull request.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Next areas to explore include cross-file type resolution and comparing reports across revisions. See [the verification coverage discussion](https://github.com/anthropics/rattle/issues/355) and [the field report on omitted guarantees](https://github.com/anthropics/rattle/issues/369) for the motivation.

Independent community project. Licensed under [Apache 2.0](LICENSE).
