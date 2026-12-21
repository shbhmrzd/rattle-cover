# Mutable state coverage in v0.10

**10,346 of 10,541 original skips (98.2%)** now produce an analysis. 195 remain skipped.
Both versions surveyed the same [Rattle commit](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56) with `--bazel --specs`.
All 7,643 regular sources were selected. The same two [negative syntax tests](repository-coverage.md#source-inventory) failed in both runs.

Each original skip with the exact reason `unsupported mutable type or model` must match one analyzed or skipped declaration by source path, qualified function name and line.
The check rejects missing and duplicate matches. Changing the skip reason earns no credit.

## Original skips by area

| Under `rattle/` | v0.9 skips | Now analyzed | Still skipped |
| --- | ---: | ---: | ---: |
| compiler | 9,939 | 9,873 | 66 |
| third_party | 264 | 259 | 5 |
| library | 221 | 118 | 103 |
| tools | 53 | 53 | 0 |
| examples | 31 | 31 | 0 |
| tests | 31 | 12 | 19 |
| reference | 2 | 0 | 2 |

## What the extra analysis tells us

- 10,345 recovered functions have at least one tracked final-state or IO field. The remaining function yields only return evidence. In [`Condvar::word`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/library/third_party/rust/std/src/sync/mutex/condvar.rt#L74) the receiver contains an atomic with a unit model. The returned loan still has two endpoints.
- 5,200 have a recognized postcondition. 2,226 have at least one nonconditional state or IO reference. A selector, mention, equality or preservation counts as a reference.
- 1,810 yield only unknown evidence. The other 8,536 have at least one classified pair, including unmentioned pairs.
- 1,382,586 of the 1,453,874 unmentioned pairs come from functions without a recognized postcondition. Large nested records can create hundreds of pairs in one declaration. These are syntactic observations and do not establish defects.

[`Parts::part_for`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/build/objects/src/kept/parts.rt#L229-L238) demonstrates the benefit.
Its receiver contains hash maps. Tracking them as whole values lets the scanner distinguish the preservation of `self.new.made` from the promise about `result.group`.
The [`joined_keys` example](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/codegen/optimizing/passes/simplify/tests/shapes/src/cases.rt#L20) from v0.9 can now be analyzed too. It has no written postcondition, so this one declaration adds 1,079 unmentioned pairs.

## Remaining reasons

| Current reason for an original skip | Count |
| --- | ---: |
| unsupported mutable type or model | 193 |
| raw memory contract | 1 |
| unsupported mutable parameter | 1 |

For example, [`Names`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/driver/tests/programs/samples/calculator/library/src/parse.rt#L5-L10) depends on a map imported without a resolvable build edge.
[`reach`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/update/dependents.rt#L68-L73) takes an optional mutable reference.
[`borrowed`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/library/core/tests/pointer_moves/non_null/src/lib.rt#L18-L24) needs a raw memory contract.

## Whole repository

| Measure | v0.9 | v0.10 |
| --- | ---: | ---: |
| Named function patterns | 78,897 | 78,897 |
| Outside scan | 11,067 | 10,339 |
| Analyzed | 45,198 | 62,192 |
| Skipped | 22,632 | 6,366 |
| With a postcondition | 20,588 | 28,674 |
| Only unknowns | 4,331 | 6,781 |
| Field/outcome pairs | 129,003 | 2,443,070 |
| Unknown pairs | 48,857 | 610,067 |

The scanner analyzes 62,192 of 68,558 encountered signatures (90.7%) and 78.8% of named `fn` patterns.
The latter is a lexical estimate that can include macros and invalid code.
The repository-wide count for `unsupported mutable type or model` is 246.
Only 193 of those belong to the original group. Newly reached declarations and changes in the first failing check can add new skips.

[Reproduce the comparison and export all rows](validation.md#mutable-state-comparison) · [Resolution rules](analysis.md#mutable-state-resolution)
