# Whole-record predicate coverage in v0.11

**142,029 of 610,067 unknown field/outcome pairs (23.3%)** received a more specific label.
468,038 remain unknown. Of the reclassified pairs, 140,227 concern mutable state or IO and 1,802 concern results.

Both binaries used `--bazel --specs` on the same [Rattle commit](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56). The comparison matches each declaration by path, qualified name and line. It checks the reported transitions against the change in each function’s evidence counts. Only existing unknowns can change.

| New label | Pairs | Interpretation |
| --- | ---: | --- |
| Preserved | 17,538 | A matching old-state equality or an unchanged field in a record update |
| Mentioned | 31,285 | A direct read, which can be as narrow as checking a list length |
| Unmentioned | 93,206 | No reference found after following the supported predicates |
| Still unknown | 468,038 | Insufficient evidence |

Of 12,433 declarations with unknown pairs, 4,342 gained at least one classification and 876 have no unknowns left. The number with **only** unknowns fell from 6,781 to 4,508.
A single large record can contribute hundreds of pairs. An unmentioned field can be intentional. These counts do not measure proof success or defects.

## Original unknowns by area

| Under `rattle/` | Original | Preserved | Mentioned | Unmentioned | Remaining |
| --- | ---: | ---: | ---: | ---: | ---: |
| compiler | 582,872 | 15,746 | 29,954 | 91,896 | 445,276 |
| third_party | 25,737 | 1,788 | 1,311 | 1,307 | 21,331 |
| library | 828 | 0 | 0 | 0 | 828 |
| examples | 615 | 4 | 20 | 3 | 588 |
| tests | 15 | 0 | 0 | 0 | 15 |

## Reading the evidence

[`hides_counters`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/codegen/optimizing/passes/simplify/src/steps/reshaping.rt#L58-L63) promises `Stays s.old s.new`.
[The definition](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/codegen/optimizing/passes/simplify/specs/Bounds/Lent.antt#L38-L39) equates the roles and analyses to their previous values. This accounts for 59 preserved paths. The size promise is guarded by an implication. 349 pairs stay unknown.

Try [the ledger example](../examples/ledger) to see each new label. Use `analyze --specs --bazel` on a workspace to inspect paths and definition locations. Conditional outcomes, unresolved imports, implicit module arguments and opaque whole-record calls can still leave fields unknown.

## Inventory checks

Both versions selected 7,643 regular sources. The same two [negative syntax fixtures](repository-coverage.md#source-inventory) failed in both runs. The 62,192 analyzed signatures, 6,366 skips and 2,443,070 field/outcome pairs are unchanged.

[Reproduce the comparison and export a CSV](validation.md#whole-record-comparison) · [Resolution rules](analysis.md#whole-record-predicates)
