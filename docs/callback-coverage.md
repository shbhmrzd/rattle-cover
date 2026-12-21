# Higher-order predicates and lambdas in v0.13

**65,987 of 394,654 v0.12 unknown pairs (16.7%)** gained a classification across 856 functions. 36 functions have no unknowns left. Of the newly classified pairs, 65,963 concern mutable state or IO and 24 concern results.

| v0.13 evidence | Original unknowns | Meaning |
| --- | ---: | --- |
| Preserved | 47,110 | Explicit equality with the corresponding old state |
| Mentioned | 5,501 | A field reference without a preservation claim |
| Conditional | 2,992 | A reference under a premise or a constructor case |
| Unmentioned | 10,384 | No reference detected after expansion |
| Still unknown | **328,667** | Insufficient evidence |

An unmentioned field is a review candidate. It can be intentional. A single large state record can contribute hundreds of pairs. No Rattle proofs were run.

## What made the difference

The intermediate build with only public re-export resolution classified **59,550** of the same original unknowns. The complete build classified **6,437 more** on net. That increment includes callback binding, library lookup, guard handling and changes to the expansion limits. The two stages can interact.

- [`bin`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/codegen/optimizing/passes/simplify/src/walk/arith.rt#L122-L126) passes a partial predicate to `Valued`. A [public import](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/codegen/optimizing/passes/simplify/specs/Walk/Told.antt#L35-L40) leads to the [record definition](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/codegen/optimizing/passes/simplify/specs/Walk/Told/Steps.antt#L266-L274).
- [`known_value`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/passes/quick-specialize/src/terms/evaluate.rt#L214-L220) supplies two arguments to [`MatchOption`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/lemmas/src/Options.antt#L52-L55). The equality between the final and initial terms applies only when the result is `none`.
- [`find_tables`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/codegen/baseline/src/prologue.rt#L203-L205) passes facts to [`OnOk`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/lemmas/src/Results.antt#L48-L61). The resolver follows the lambda through `IfOk` and records the `Ok` condition.

## Previously classified pairs

No classified pair became unknown. These changes are outside the 394,654 original unknowns.

| Earlier label | New label | Pairs |
| --- | --- | ---: |
| conditional | mentioned | 1 |
| conditional | preserved | 166 |
| mentioned | conditional | 2 |
| mentioned | preserved | 48 |

The two mentions that became conditional concern `terms.new.nodes` in [`field`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/passes/quick-specialize/src/terms/fields.rt#L327-L337) and [`reached`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/passes/quick-specialize/src/decode/values.rt#L368-L378). [`IsTermIfFound`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/passes/quick-specialize/specs/Internal/Terms/Steps.antt#L255-L256) passes the length comparison as a proposition. [`IfFound`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/passes/quick-specialize/specs/Internal/Terms/Steps.antt#L124-L125) requires it only when the result differs from `no_index`.

## Validation and limits

The three builds use [the same Rattle revision](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56) with `--bazel --specs`. The comparison matches every field path and outcome on 2,443,070 pairs, reconciles each function with independent CLI surveys and checks that existing guards survive where the label stays conditional. All builds analyzed 62,192 declarations, skipped 6,366 and reported the same two [malformed syntax fixtures](repository-coverage.md#source-inventory).

Opaque calls, unsupported binders, pattern matches outside the recognized cases and untracked payloads can leave fields unknown. Check the displayed premise before relying on a conditional reference.

[Reproduce the comparison and export CSV](validation.md#callback-comparison) · [Resolution rules](analysis.md#higher-order-predicates-and-lambdas)
