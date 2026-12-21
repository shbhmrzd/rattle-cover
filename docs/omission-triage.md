# Reviewing the 36,630 omissions from v0.14

**Four contract questions deserve a first look.** Another 38 pairs have local effects to trace.
No defect has been established. A deliberate abstraction can omit a write even when the body clearly performs it.

This review matches the [pinned Rattle tree](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56) by file, function, declaration line,
outcome index and field. It selects only pairs that changed from unknown in v0.13 to unmentioned
in v0.14. The 257 declarations span 42 files. The main resolver accounts for 34,628 pairs
and its third-party counterpart for 2,002. Both trees count independently.

## Why one omission can produce hundreds of rows

The resolver reuses [a small set of predicates](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/specs/Scopes.antt#L14-L31).
`Continues` and `Declares` reach `IsOver`, which checks items and type readiness.
This leaves 143 paths per `Scope` across 256 declarations (36,608 pairs).
Two declarations also leave 11 paths each on `Applied` through
[IsApplied](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/specs/Steps/Written.antt#L75-L77) (22 pairs).
[Scope invariants](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope.rt#L199-L220) already constrain some values.
Adding a blanket equality to a shared predicate would impose the same obligations on operations with different effects.

| Strongest local observation | Pairs | Review decision |
| --- | ---: | --- |
| Explicit exit effect | 4 | Check the four proposals below against caller needs |
| Other assignment | 12 | Trace conditions, temporary state and subsequent calls |
| Possible collection edit | 12 | Inspect the callee and prior state |
| Mutable borrow | 14 | Trace what the receiver can change |
| Shared projection without a stronger signal | 22,531 | Check identity or internal state if relevant |
| Other paths without a recognized write | 14,057 | Keep open for alias and helper analysis |

## Four candidate guarantees

| Assignment | Field | Clause to review |
| --- | --- | --- |
| [`Scope::inherit`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/generics/inherited.rt#L53) | `self.new.inherited` | `ensures { self.new.inherited ≡ length self.new.parameters }` |
| [`Scope::adopt`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/generics/inherited.rt#L139) | `self.new.inherited` | `ensures { self.new.inherited ≡ 0 }` |
| [`Scope::set_own_name`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/named_impl.rt#L102) | `self.new.own_name` | `ensures { IsSome self.new.own_name }` |
| [`Scope::ty_without`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/witness.rt#L225) | `self.new.goals` | `ensures { IfErr result (λ _. (self.new.goals ≡ self.old.goals)) }` |

- **Inherited parameters.** `inherit` records the final parameter count. `adopt` calls it and then resets the count to zero.
  [Export](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/generics/export.rt#L20-L27) uses that distinction and
  [derive](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/steps/derive.rt#L50-L52) adopts parameters. Check the length model and checked integer conversion.
- **Presence of the impl name.** `set_own_name` constructs a name. [Name resolution](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/named_impl.rt#L172-L174)
  tests its presence. The existing invariant bounds a name when present. The candidate promises presence on return.
- **Retry on failure.** [ty_without](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/witness.rt#L204-L227) restores the saved goals after a failed attempt.
  [Associated types](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/headers/impls/associated.rt#L50-L71) can retry. The proposal applies only on `Err`.
  It makes no promise about goals on success.

A trial added these four clauses and the needed imports to an in-memory source map.
Five labels changed. The inherited count and the parameters it depends on became mentioned, the reset
became an equality, and the name and goals became mentioned. The scanner records the inline error
clause as a mention and does not prove rollback or even encode its guard in that label.
The trial checked every other field label and recorded condition for stability. It did not type-check
or prove the proposed clauses. No upstream files changed.

## Where to look next

The other assignments include transient flags, error recording and writes followed by further calls.
For example, [part_of](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/projection.rt#L96-L116) puts back a vector that another call
can modify. Reinstalling it does not establish preservation. For
[push_goal](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/witness.rt#L195-L202), check what `cover` allows before promising append-only behavior.
A single borrow in [argument processing](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/path/arguments.rt#L342-L367) reaches several leaves.
The table links the strongest observation for each remaining pair with local evidence.

| Source | Field | Observation |
| --- | --- | --- |
| [`declare_bounds`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/headers/impls.rt#L320) | `scope.new.awaits_self` | field assignment |
| [`subject`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/headers/impls.rt#L426) | `scope.new.has_dyn_self` | field assignment |
| [`subject`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/headers/impls.rt#L426) | `scope.new.has_unsized_self` | field assignment |
| [`declare_inputs`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/headers/results.rt#L117) | `scope.new.is_in_table` | field assignment |
| [`Scope::with_shared_bindings`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/bound/sharing.rt#L130) | `self.new.missing_witness` | field assignment |
| [`Scope::witness_of_fixed`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/bound/sharing/fixed.rt#L91) | `self.new.missing_witness` | field assignment |
| [`Scope::assume_in_order`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/generics.rt#L198) | `self.new.awaits_witness` | field assignment |
| [`Scope::copy_generics`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/generics/copied.rt#L38) | `self.new.is_copied` | field assignment |
| [`Scope::inherit`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/generics/inherited.rt#L35) | `self.new.levels` | field assignment |
| [`Scope::part_of`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/projection.rt#L115) | `self.new.goals` | field assignment |
| [`Scope::declared_type`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/third_party/rust/compiler/resolve/src/scope/ty.rt#L95) | `self.new.inert` | field assignment |
| [`Scope::discriminant`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/third_party/rust/compiler/resolve/src/scope/ty.rt#L118) | `self.new.inert` | field assignment |
| [`Scope::assume_bound`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/bound.rt#L91) | `self.new.outlives` | collection edit |
| [`Scope::assume_if_static`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/family.rt#L365) | `self.new.outlives` | collection edit |
| [`Scope::add_default`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/generics.rt#L314) | `self.new.defaults` | collection edit |
| [`Scope::copy_outlives`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/generics/copied.rt#L108) | `self.new.outlives` | collection edit |
| [`Scope::assume_borrows`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/generics/from_trait.rt#L116) | `self.new.outlives` | collection edit |
| [`Scope::inherit`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/generics/inherited.rt#L36) | `self.new.maybe_sized` | collection edit |
| [`Scope::inherit_parameter`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/generics/inherited.rt#L81) | `self.new.parameters` | collection edit |
| [`Scope::inherit_outlives`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/generics/inherited.rt#L125) | `self.new.outlives` | collection edit |
| [`Scope::declare_unnamed`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/impl_trait.rt#L65) | `self.new.impl_types` | collection edit |
| [`Scope::add_returned`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/impl_trait.rt#L80) | `self.new.impl_types` | collection edit |
| [`Scope::assume_impl`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/returned.rt#L84) | `self.new.returned` | collection edit |
| [`Scope::push_goal`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/witness.rt#L201) | `self.new.goals` | collection edit |
| [`Scope::push_until_task`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/path/arguments.rt#L361) | `applied.new.arguments.levels` | mutable loan |
| [`Scope::push_until_task`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/path/arguments.rt#L361) | `applied.new.arguments.lifetimes` | mutable loan |
| [`Scope::push_until_task`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/path/arguments.rt#L360) | `applied.new.terms.are_inferred` | mutable loan |
| [`Scope::push_until_task`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/path/arguments.rt#L360) | `applied.new.terms.next` | mutable loan |
| [`Scope::push_until_task`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/path/arguments.rt#L360) | `applied.new.terms.position` | mutable loan |
| [`Scope::push_until_task`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/path/arguments.rt#L360) | `applied.new.terms.segment.arguments` | mutable loan |
| [`Scope::push_until_task`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/path/arguments.rt#L360) | `applied.new.terms.segment.name.node.index` | mutable loan |
| [`Scope::push_until_task`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/path/arguments.rt#L360) | `applied.new.terms.segment.name.node.tree.now.nodes` | mutable loan |
| [`Scope::push_until_task`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/path/arguments.rt#L360) | `applied.new.terms.segment.name.node.tree.now.text` | mutable loan |
| [`Scope::push_until_task`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/path/arguments.rt#L360) | `applied.new.terms.segment.name.node.tree.now.tokens` | mutable loan |
| [`Scope::push_until_task`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/path/arguments.rt#L360) | `applied.new.terms.shape` | mutable loan |
| [`Scope::push_found`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/path/arguments.rt#L438) | `applied.new.arguments.levels` | mutable loan |
| [`Scope::push_found`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/resolve/src/scope/path/arguments.rt#L438) | `applied.new.arguments.lifetimes` | mutable loan |
| [`Scope::computed`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/third_party/rust/compiler/resolve/src/scope/ty.rt#L315) | `self.new.numbers` | mutable loan |

## Scope and checks

The ordinary `survey --specs --bazel --omissions` command includes all 182,085 gaps exposed
by predicate expansion on this tree, including older ones. Its 15 syntactic candidates
have not all had caller review. Use [the comparison script](validation.md#omission-comparison)
to isolate the 36,630 pairs and export either the 42 local observations or every pair.

The comparison checked 2,443,070 field/outcome keys against v0.14.
Raw labels, conditions and existing priority decisions stayed intact. The survey retains two
expected syntax-error fixtures. Macros, aliases, whole-record replacement, helper calls and
unrecognized mutations can all escape this local scan. No group is an estimate of confirmed false positives.
