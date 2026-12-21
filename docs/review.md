# What the eight review cases tell us

v0.7 revisits the [eight rows](triage.md#review-8) that v0.6 marked for review. **Three have concrete candidate clauses, two have an explanation for leaving the contract as written, and three still need a decision.** The eight are field/outcome pairs across seven functions. They are separate from the three priority preservation candidates.

## Three clauses worth testing

| Function and field | Evidence in the body | Candidate postcondition |
| --- | --- | --- |
| [`Pair::raise`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/programs/keyed/pairs/src/lib.rt#L56) · `self.new.high` | The only assignment takes the argument when the key comparison succeeds. Otherwise the old value remains. | `ensures { (self.new.high ≡ self.old.high) ⊎ (self.new.high ≡ high) }` |
| [`twice`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/programs/levels/leveled/src/lib.rt#L33) · `result.first.byte` | Both fields receive `it`. The contract already equates the second with `it`. The first has a single tracked leaf. | `ensures { result.first ≡ it }` |
| [`keeps_key`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/prover/clones/claims/src/lib.rt#L19) · `result.size` | The body returns the derived clone of a shared input. The outer record holds a primitive size. | `ensures { result.size ≡ cache.now.size }` |

The [Rattle reference](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/docs/REFERENCE.md) describes the disjunction `⊎` and the old, new and shared views of a value. The first clause limits the possible values. It leaves the choice between them unspecified. A caller that needs the larger key would need a stronger condition.

The second clause may add little for a caller interested only in the byte. The [proof of `byte_of`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/programs/levels/leveled/proofs/Lib.antt#L18) uses the type invariant to recover the value seven. The third clause commits future implementations to copying the size. Decide whether the interface should promise that before adding it.

## Two explanations

| Function and field | Why an equality could mislead |
| --- | --- |
| [`keeps_key`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/prover/clones/claims/src/lib.rt#L11) · `result.memo.hits` | The inner type implements its own clone. Its relation compares keys and the constructor sets hits to zero. An input with seven hits would violate a promise to preserve hits. The key relation alone also gives callers no guarantee of a reset. |
| [`any_suit`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/programs/impl_trait/cards/src/lib.rt#L51) · `result` | The clause fixes the implementation's scalar `size` at 13. The trait has no receiver methods. That fact can be useful independently of the particular card returned. |

## Three decisions still open

| Function and field | Decision for the author |
| --- | --- |
| [`greet`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/programs/by_hand/clauses/src/lib.rt#L53) · `result` | One IO event is promised. Which success counts or errors should the caller be able to rely on? |
| [`last_piece`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/programs/shapes/shape/src/lib.rt#L35) · `shape.new` | The loop calls `split_off` on a mutable trait object. The return bound says nothing about the remaining shape. Which state changes are allowed? |
| [`checked`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/programs/triples/trait_specs/src/lib.rt#L12) · `result` | The [proof](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/programs/triples/trait_specs/proofs/Lib.antt#L44) uses the fact about a positive factor. The numerical bound appears in a different triple with a stronger precondition. Should the wrapper require that precondition and expose a bound? |

## How to interpret the numbers

Adding the three clauses to temporary copies changed the first field to `mentioned` and the next two to `equality`. The raw count fell from 131 to 128 on those copies. Removing the same clauses triggered three regressions. The original 86 files still have all 131 omissions, including both explained cases. The 276 analyzed functions and 10 unknown pairs stayed constant.

These checks exercise the scanner. They establish neither that a new clause is needed nor that a Rattle prover will accept it. The tool reads source tokens. The remarks about upstream proofs above come from manual inspection. See the [rules](analysis.md#assessing-review-cases) and [reproduction steps](validation.md#rechecking-the-eight-review-cases).
