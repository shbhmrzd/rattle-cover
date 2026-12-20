# Reading a coverage report

## Supported source

The scanner reads free functions at file scope and direct `impl Name` methods on local named structs. It tracks primitive integers, booleans, flat tuples of 2–12 primitives, and local records with primitive or nested named fields. It recognizes mutable arguments, including `&mut self`, even on functions without a return value. Generic input binders are accepted when output shapes can be determined independently.

Only the supported explicit clauses in the current file contribute evidence. The scanner skips unknown layouts and recognized custom `Model` or `Owns` outputs. Ghost invariants are not state fields. Struct expansion is bounded to 16 levels and 4,096 leaf fields. Inline modules, trait impls, macro expansion and imported types are outside the scan. Skipped counts cover signatures encountered by the scanner, not all functions in a crate.

## Outcomes and ambiguity

Conditions of the form `result.ok ≡ true → ...` or `state.new.status ≡ 0 → ...` select outcomes. Repeated conditions are grouped. Unconditional evidence applies to all recognized outcomes. Without a recognized guard the report uses one row for all returns. A missing branch that was never written cannot be inferred. Different selectors may overlap, so unresolved fields on those paths are marked unknown.

`s.new ≡ s.old` covers every recognized field of that record. An equality for a nested record covers only its descendants. A relation between two outputs is a mention. A whole-record predicate may leave fields unknown. If a field has several labels, the first applicable label in the [README table](../README.md#how-it-works) wins. This is a display convention, not a measure of logical strength.

The scanner tokenizes a subset of Rattle and AnTT. Use spaced operators, as in the examples. Whitespace can affect AnTT names. The scanner cannot resolve models across files, follow arbitrary proof terms, prove that an outcome is reachable or determine which fields the body writes. It can produce both misses and false alarms.

## Comparing snapshots

Files match by relative path in directory and Git modes. Two supplied files are paired even if their names differ. Git mode scans only changed regular `.rt` blobs across the repository. The filesystem scan skips symlinks, `.git` and `target`. A rename appears as a removal and an addition. Matching uses the qualified function name, guard and field path. A duplicate supported function name in one file is an error.

Unchanged evidence is quiet. Adding an unmentioned field to a new function or outcome counts as a regression. Restoring a reference counts as an improvement. A removed tracked item or newly opaque predicate requires review. If no field findings were emitted for a function, changes to its parsed signature or clause tokens still produce a review note. Comments, clause order and body-only edits are ignored. The comparison does not establish semantic compatibility or catch every edit within a function. In particular, it does not inspect attributes, separate specification files or the proof build configuration.

## Machine-readable output

- `analyze --json` emits schema version 2. Each file has a path, supported functions with branches and field labels, and skipped signatures with reasons. The summary counts unmentioned and unknown field/outcome pairs separately.
- `diff --json` emits its own schema version 1. The root includes the input mode and names, summary and findings. Each finding includes a level, reason, path, function, condition, field, before and after labels, and old and new line numbers. Unavailable values are null. A line identifies the first matching guard, or the function declaration for unconditional evidence. Paths in a direct two-file comparison name the second input.
- Output is deterministic for identical inputs. Use the process exit code to check whether the command completed or the selected policy triggered. Invalid input can terminate before a JSON document is available.
