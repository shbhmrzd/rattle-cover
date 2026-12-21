# Parameterized modules and guarded predicates in v0.12

**73,384 of 468,038 original unknowns (15.7%)** gained a classification across 3,325 functions. 876 functions that had unknowns now have none. Of the resolved pairs, 71,875 concern mutable state or IO and 1,509 concern results.

| v0.12 label for a v0.11 unknown | Pairs | What the scanner found |
| --- | ---: | --- |
| Preserved | 15,665 | Explicit preservation on this outcome |
| Mentioned | 11,102 | A field reference without a preservation claim |
| Conditional | 4,752 | A reference in the conclusion of a supported implication |
| Unmentioned | 41,865 | No reference detected after resolving the supported predicates |
| Still unknown | 394,654 | Insufficient evidence |

A conditional reference can depend on a test of the final state. Inspect the guard before relying on it. Unmentioned fields may be intentional. One large record can contribute hundreds of pairs.

## Where the original unknowns went

| Under `rattle/` | Original | Preserved | Mentioned | Conditional | Unmentioned | Still unknown |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| compiler | 445,276 | 13,084 | 9,804 | 4,444 | 41,841 | 376,103 |
| third_party | 21,331 | 2,581 | 1,281 | 296 | 24 | 17,149 |
| library | 828 | 0 | 4 | 0 | 0 | 824 |
| examples | 588 | 0 | 13 | 12 | 0 | 563 |
| tests | 15 | 0 | 0 | 0 | 0 | 15 |

## Other changes

0 previously classified pairs became unknown. The repository now has **394,654 unknown pairs**. Functions with only unknown evidence fell from 4,508 to 3,865.

| Earlier label | New label | Pairs outside the original unknowns |
| --- | --- | ---: |
| mentioned | preserved | 84 |

## Reading the evidence

- [`KeepsValues`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/codegen/quick/specs/Internal/Code/Sized.antt#L166-L178) inherits four module arguments. The call to `StillFits` reuses those arguments. The final values and owners have explicit old-state equalities.
- [`Stays`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/codegen/optimizing/passes/simplify/specs/Bounds/Lent.antt#L38-L39) preserves roles and analyses directly. The size requirements for the final scratch space depend on `ScratchSized` holding on entry. The guard stays visible in the field report.
- Missing or ambiguous imports, hidden higher-order uses, complex binders and disjunctions can still prevent a classification. This is a syntactic review. No proofs were run.

## Validation

Both versions surveyed [the same upstream revision](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56) with `--bazel --specs`. Both selected 7,643 regular sources and reported the same two [negative syntax fixtures](repository-coverage.md#source-inventory). The comparison matches paths, declaration names and lines, outcome conditions and lines, and field paths across all 2,443,070 pairs. It checks the transitions against independent CLI surveys for 62,192 analyzed declarations and verifies the same 6,366 skips.

[Reproduce the comparison and export CSV](validation.md#guarded-predicate-comparison) · [Resolution rules](analysis.md#parameterized-modules-and-guards)
