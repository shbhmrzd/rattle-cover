# rattle-cover

Find returned fields that disappear from a [Rattle](https://github.com/anthropics/rattle) contract on one outcome. A small, unofficial Rust CLI for reviewing explicit `ensures` clauses.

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

## Try it

Use a current stable Rust toolchain with Cargo. The first build downloads the dependencies in Cargo.lock. No Rattle compiler is required.

```sh
git clone https://github.com/shbhmrzd/rattle-cover.git
cd rattle-cover
cargo run --locked -- analyze examples/booking.rt
cargo run --locked -- analyze examples/booking_fixed.rt --fail-on-gap
cargo run --locked -- analyze examples --json
```

To install the CLI locally, run `cargo install --locked --path .`. Then run `rattle-cover analyze [PATH] [--json] [--fail-on-gap]`. With no path, it scans the current directory. Directories are searched recursively for `.rt` files, skipping symlinks, `.git` and `target`. The analyzer reads source locally and never executes the scanned program.

| Exit | Meaning |
| --- | --- |
| 0 | Review completed. Findings are informational by default. |
| 1 | With `--fail-on-gap`, at least one field was unmentioned on a reviewed outcome. |
| 2 | Invalid invocation, unreadable input, detected parsing error, no files or no supported functions. |

JSON schema version 1 includes a summary and a list of files, functions, branches and field labels. Counts refer to field and branch pairs. Inspect unknowns and skipped functions separately. They do not trigger exit 1.

## What the labels mean

| Label | Evidence in the written contract |
| --- | --- |
| `selector` | This field selects the outcome, such as `result.2 ≡ 0`. |
| `equality` | A direct equality relates the field to an expression without `result`. |
| `mentioned` | The field appears in a recognized clause, for example a bound. |
| `unknown` | An opaque or unsupported expression may refer to the field. |
| `unmentioned` | No explicit reference was found for this outcome. Review whether one is intended. |

The strongest recognized label in the table wins, from top to bottom. An equality can be weak, a field may be intentionally unspecified, and an indirect condition may provide the intended guarantee. **This tool does no formal verification.** The examples are scanner fixtures and have not been compiled with Rattle.

## Scope of the first version

- A small token scanner reads file-level free functions returning primitive integers, booleans or flat tuples of these types. It skips nested items, including methods and inline modules. Skipped counts cover only the top-level signatures the scanner encounters.
- The scanner groups clauses with the same explicit guard of the form `result.N ≡ literal → ...`, with an integer or boolean literal. It also handles scalar `result`, named clauses, conjunctions and unconditional references. Without recognized guards it emits a single row for all returns.
- A branch here is a written condition. The scanner cannot discover a missing branch, establish that guards are exhaustive, or infer paths from function bodies. An unsupported condition may leave fields unknown.
- This is a subset of Rattle and AnTT syntax. Use spaced operators as shown above. The scanner does not resolve names, macros, types, aliases, models, mutable references, traits or external predicates. It may miss cases or produce false positives. Run the Rattle compiler separately.

## Contributing

Small examples with an expected report are especially useful. For a new rule, include a case that should trigger it and a near miss that should stay quiet. Run the same checks as CI before opening a pull request.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Next areas to explore include struct projections, changes through mutable references and comparing reports across revisions. See [the verification coverage discussion](https://github.com/anthropics/rattle/issues/355) and [the field report on omitted guarantees](https://github.com/anthropics/rattle/issues/369) for the motivation.

Independent community project. Licensed under [Apache 2.0](LICENSE).
