# Pattern matching and constructor payloads in v0.14

**84,303 of 328,667 v0.13 unknown pairs (25.6%)** gained a classification in 1,098 functions. Of those, 376 functions have no unknowns left. The scanner found positive evidence for **47,673 pairs**. It found no reference for the remaining 36,630 newly classified pairs.

| v0.14 label | Previously unknown pairs | Interpretation |
| --- | ---: | --- |
| Preserved | 19,635 | Explicit equality with the corresponding old state |
| Mentioned | 7,465 | A syntactic reference without a preservation claim |
| Conditional | 20,573 | A reference under a constructor case or premise |
| Unmentioned | 36,630 | No detected reference after expanding supported predicates |
| Still unknown | **244,364** | Insufficient evidence |

84,188 newly classified pairs concern mutable state or IO and 115 concern results. One large record can account for hundreds of pairs.

## What changed

The pattern-only build classified 19,688 of the original unknowns, all conditional. The full build with record builders, selector arguments and qualified constructor payloads added **64,615 more on net**. The two stages interact.

- [`Matched`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/codegen/optimizing/passes/simplify/specs/Rules/Matching.antt#L149-L151) has separate equations for `Option.none` and `Option.some`. At [the call site](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/codegen/optimizing/passes/simplify/src/walk/deciding/matches.rt#L208-L211), the former preserves the walk. The latter passes the operand payload to `Valued`. A field mentioned in both arms still carries the conditions.
- [`begin`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/codegen/quick/src/from_code/control.rt#L205-L212) passes [`both r.new s.new`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/codegen/quick/specs/Internal/Code/Reading.antt#L73-L78) to [`Goes`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/codegen/quick/specs/Internal/Code/Scopes.antt#L216-L218). Under `Step.Done`, the next position flows to a callback. Under `Step.Enters`, scope and position have separate bindings. The scanner finds conditional evidence for 283 of the 504 previously unknown pairs in this function.
- [`Looks`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/codegen/quick/specs/Internal/Code/Vectors.antt#L35-L38) copies the reader with two overrides. Substituting each record member at [`sides_of`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/codegen/quick/src/from_code/roads.rt#L119-L133) links 260 previously unknown pairs to the correct mutable input as preserved fields.

## Interpreting the missing references

These pairs come from 257 declarations. 255 of them contribute exactly 143 pairs each. 34,628 newly unmentioned pairs occur in `compiler/resolve` and 2,002 in its vendored Rust copy. [`Declares` and `Continues`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/specs/Scopes.antt#L14-L31) pass a selector on the old scope into `IsOver`. The selector reaches `definitions.now.items`. A separate check mentions `type_count`. Other fields in the scope may intentionally remain unconstrained. Review the shared predicates before opening individual findings. This is syntactic coverage and no proof was run.

## Previously classified pairs

No previously classified pair became unknown. The following transitions are outside the 328,667 original unknowns.

| Earlier label | New label | Pairs |
| --- | --- | ---: |
| conditional | mentioned | 82 |
| conditional | preserved | 4 |
| mentioned | preserved | 412 |

## Validation and limits

All three builds analyzed 62,192 declarations, skipped 6,366 and reported the same two [negative syntax fixtures](repository-coverage.md#source-inventory) on [one upstream revision](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56). The comparison matches 2,443,070 field paths and outcomes, preserves existing guards where evidence stays conditional and checks every function against independent CLI surveys using `--bazel --specs`.

Overlapping patterns, nested destructuring and opaque computations can still prevent resolution. A symbolic payload never creates a field path on the enclosing enum.

[Reproduce this comparison and export CSV](validation.md#pattern-comparison) · [Resolution rules](analysis.md#pattern-matching-and-constructor-payloads)
