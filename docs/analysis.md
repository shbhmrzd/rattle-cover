# Reading a coverage report

## Supported source

The scanner reads file-level functions and inherent methods, including generic implementations on local and explicitly imported types. It tracks return values and the final state of direct mutable arguments such as `&mut self`. Only explicit `ensures` clauses contribute evidence. The scanner can read signatures containing bounds, `where` clauses and other supported clauses without treating cancellation, preconditions or termination conditions as postconditions.

### Finding the type

Scan the project directory to include the crate root and its modules. For `mod types;` the scanner looks for `types.rt` or `types/mod.rt`. It follows explicit paths through `crate`, `self` and `super`, grouped imports, renamed imports and named re-exports. Inline modules supply types, but functions inside them are outside the scan. A direct file input reads nearby modules for context if its own directory contains `lib.rt` or `main.rt`. Otherwise that file is read in isolation. Only the requested file appears in a single-file report.

A type alias and its fields use the names visible where they were defined. Type arguments use the names visible where they were supplied. For example, if two modules both define `Ticket`, the `Ticket` in `Slot<Ticket>` belongs to the caller's scope. Ambiguous imports and missing or cyclic layouts cause skips. The scanner does not search unrelated crates by name or expand macros and wildcard imports.

### Reading an output path

| Type or state | What a path means |
| --- | --- |
| Scalar, named record or specialized generic | `result`, `result.owner` or `result.item.owner` follows the resolved fields. |
| Tuple or tuple struct | Tuples of 2–12 items use `result.0`. Tuple structs use `result.field-0`. |
| Direct mutable argument | `b.new.item` is the final value of the item. |
| Returned reference | `result.now` tracks a shared reference. For a mutable loan, `result.old` and `result.new` track lending and write-back separately. |
| Abstract type parameter, associated type on a parameter, enum, array or slice | A whole-value path tracks explicit references to the value. It has no inferred internal fields. |
| Recognized containers | `Vec`, `Option`, `Result`, `Box`, `String`, `str` and `MaybeNan` are also whole values. |

Unit, ghost fields and `PhantomData` contribute no paths. Functions with no remaining output are skipped. The scanner also skips recognized custom `Model` or `Owns` output layouts, opaque `impl Trait` results, and unsupported memory, IO or specification clauses. Trait implementations fall outside the scan. Skip counts only include signatures the scanner encountered. Expansion stops after 32 levels, 4,096 leaves or 16,384 type visits per function.

## Outcomes and ambiguity

Conditions of the form `result.ok ≡ true → ...` or `state.new.status ≡ 0 → ...` select outcomes. Repeated conditions are grouped. Unconditional evidence applies to all recognized outcomes. Without a recognized guard the report uses one row for all returns. A missing branch that was never written cannot be inferred. Different selectors may overlap, so unresolved fields on those paths are marked unknown.

`s.new ≡ s.old` covers every recognized field of that record. An equality for a nested record covers only its descendants. A relation between two outputs is a mention. A whole-record predicate may leave fields unknown. If a field has several labels, the first applicable label in the [README table](../README.md#how-it-works) wins. This is a display convention, not a measure of logical strength.

The scanner tokenizes a subset of Rattle and AnTT. Use spaced operators, as in the examples. Whitespace can affect AnTT names. The scanner cannot interpret custom models, follow arbitrary proof terms, prove that an outcome is reachable or determine which fields the body writes. It can produce both misses and false alarms.

## Comparing snapshots

Files match by relative path in directory and Git modes. Two supplied files are paired even if their names differ. Each snapshot has its own type index. Git mode reads committed regular `.rt` blobs in affected source trees, starting at the nearest enclosing `lib.rt` or `main.rt` directory. It compares changed files and any unchanged files whose analysis changed. For instance, adding a field in `types.rt` can expose an omission in `lib.rt` even if the contract text stayed the same. The filesystem scan skips symlinks, `.git` and `target`. A rename appears as a removal and an addition. Matching uses the qualified function name, guard and field path. A duplicate supported function name in one file is an error.

Unchanged evidence is quiet. Adding an unmentioned field to a new function or outcome counts as a regression. Restoring a reference counts as an improvement. A removed tracked item or newly opaque predicate requires review. If no field findings were emitted for a function, changes to its whole-value scope, parsed signature or clause tokens still produce a review note. Comments, clause order and body-only edits are ignored. The comparison does not establish semantic compatibility or catch every edit within a function. In particular, it does not inspect attributes, separate specification files or the proof build configuration.

## Machine-readable output

- `analyze --json` emits schema version 2. Each file has a path, supported functions with branches and field labels, and skipped signatures with reasons. The optional `whole_values` list on a function identifies paths with no internal field analysis. The summary counts `whole_value_outputs` once per function path. It counts unmentioned and unknown field/outcome pairs separately.
- `diff --json` emits its own schema version 1. The root includes the input mode and names, summary and findings. Each finding includes a level, reason, path, function, condition, field, before and after labels, and old and new line numbers. Unavailable values are null. A line identifies the first matching guard, or the function declaration for unconditional evidence. Paths in a direct two-file comparison name the second input.
- Output is deterministic for identical inputs. Use the process exit code to check whether the command completed or the selected policy triggered. Invalid input can terminate before a JSON document is available.
