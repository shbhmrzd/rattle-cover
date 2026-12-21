# Rechecking the ten unknown pairs

On the **same 86 source files**, v0.8 classified eight of the ten field/outcome pairs that v0.7 left unknown. Supplying one additional upstream spec file classified the remaining two. Both runs analyzed the same 276 functions, with 52 skips. The scanner inspects written evidence and does not check proofs.

| Input | Unknown pairs | Functions with only unknowns | Unmentioned pairs |
| --- | ---: | ---: | ---: |
| v0.7 on the 86 entry points | 10 | 8 | 131 |
| v0.8 on those same files | 2 | 1 | 131 |
| v0.8 with the matching `rings/specs/Lib.antt` | 0 | 0 | 132 |

## Eight classifications from source alone

| Function | Field | v0.8 | Evidence |
| --- | --- | --- | --- |
| [`keep`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/programs/levels/block/src/lib.rt#L6) | `result` | Mentioned | The same quantified predicate applies to the input and the result. |
| [`Point::later`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/prover/clause_names/src/lib.rt#L12) | `result.x` | Equality | Substituting `self` for `other` makes the premise reflexive. The conclusion equates the returned point with the input. |
| [`Point::by_triple`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/prover/clause_names/src/lib.rt#L21) | `result.x` | Equality | The same form appears in the postcondition of a partial triple. |
| [`Point::by_rule`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/prover/clause_names/src/lib.rt#L30) | `result.x` | Equality | The same form appears in the postcondition of a `total_if` triple. |
| [`Pair::new`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/programs/orders/sorted/src/lib.rt#L37) | `result.low` | Conditional | Each key comparison selects a different input for the lower field. |
| [`Pair::new`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/programs/orders/sorted/src/lib.rt#L37) | `result.high` | Conditional | Both comparisons also constrain the upper field. The scanner keeps the two guards separately. |
| [`exponent`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/programs/quadratic/roots/src/lib.rt#L36) | `result` | Conditional | The exponent must be 2047 when the input is NaN. Other inputs have no promise here. |
| [`visit`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/programs/queue/tree/src/lib.rt#L21) | `tree.new` | Conditional | The equality depends on the queue draining. |

The [Rattle reference](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/docs/REFERENCE.md) describes implication in AnTT. The scanner does not try to prove that input guards are exhaustive. A conditional reference leaves callers responsible for checking the condition.

## Two classifications with extra context

[`bud`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/prover/derives/rings/src/lib.rt#L12) promises a count of one for the entire returned tree. The source alone gives no field breakdown. The [helper equation](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/prover/derives/rings/specs/Lib.antt#L11) destructures the record in declaration order.

| Field | With `--specs` | Why |
| --- | --- | --- |
| `result.children` | Mentioned | The helper passes the children to another counting function. No specific contents are inferred. |
| `result.value` | Unmentioned | The first slot is a wildcard. The helper ignores the stored value. |

A caller may care that the new tree stores the supplied value. Adding `ensures { result.value ≡ value }` in a temporary copy changed only that label to equality. Reversing the diff produced one regression. This is a candidate contract improvement. The upstream source was left untouched.

See [supported forms](analysis.md#conditional-and-quantified-evidence) and [reproduction steps](validation.md#rechecking-the-ten-unknowns).
