# Reading a coverage report

## Repository survey

`survey [DIRECTORY]` scans regular `.rt` files below the directory, including untracked files. `survey --git REV` scans the entire committed tree from the current repository, even when run inside a subdirectory. Use a full commit ID for repeatable results. Both modes skip `.git`, include directories named `target` and list `.rt` symlinks without following them. A local build directory can contain generated sources. Prefer Git mode when measuring checked-in code.

The same module lookup and optional `--bazel` and `--specs` rules apply as in `analyze`. The scanner builds one shared index, excluding files that fail tokenization. A later signature scan error discards that file’s findings. Its indexed types can still supply context to other files. Missing context can cause additional skips.

`survey --json` emits schema version 1. Add `--signatures` for an optional `signatures` list on each file with analyzed functions. Each row includes `name`, declaration `line`, a `postcondition` flag and the four evidence totals. `state_pairs` counts mutable and IO pairs, excluding returned loans. `state_referenced` counts the subset with a reference, excluding conditional evidence. Use the file, name and line together to match declarations on identical sources. Lines can move between revisions. When predicate resolution reclassifies an unknown, the optional `resolved_unknowns` map counts the transitions by destination label.

Use `files[path].counts` to locate problems and `files[path].skipped` for names, line numbers and reasons when present. The top-level `counts` sums the successful file rows. `errors` maps failed paths to diagnostics. `symlinks` lists skipped links. `source_paths` counts regular files and links, `regular_files` includes failures, `scanned_files` excludes failures and `files_with_functions` counts reports containing at least one analyzed function.

| Count | Interpretation |
| --- | --- |
| `named_fn_tokens`, `outside_scope` | The lexer finds `fn name(` or `fn name<` patterns anywhere in each scanned file. The second count tracks those the signature scanner never visited. Macros and malformed declarations can make lexical counts differ from real functions. |
| `analyzed`, `skipped` | Signatures yielding output analysis and signatures with an explicit skip reason. Their sum is the denominator for the displayed analysis rate. A malformed signature can be skipped without matching the lexical pattern. |
| `no_output`, `skip_reasons` | A subset of skips without a supported output, and the report-wide histogram of all skip reasons. Unresolved import paths are grouped. |
| `with_postcondition` | Analyzed functions with an explicit `ensures` or supported triple postcondition. |
| `with_reference`, `fully_referenced`, `unknown_only` | Analyzed functions with at least one reference, references on all pairs, or only unknowns. These counts can overlap with the postcondition count. |
| `field_outcomes` | Sum of `referenced`, `conditional`, `unmentioned` and `unknown`. References include mentions, selectors, equalities and preservation. Conditional references are counted separately. |
| `unknown_state`, `unmentioned_without_postcondition` | Subsets of unknown pairs on mutable state or IO, and unmentioned pairs in functions lacking a recognized postcondition. |

Exit **0** means every selected regular source produced a report, including files with no eligible functions. Exit **1** includes the partial report and all per-file errors, even if every file failed. Exit **2** covers invalid arguments, unreadable inputs, invalid UTF-8, Git errors and absence of regular source files. Existing `analyze` and `diff` error and failure policies are unchanged.

## Supported source

The scanner reads file-level functions and inherent methods, including generic implementations on local and explicitly imported types. It tracks return values and the final state of direct mutable arguments such as `&mut self`. Explicit `ensures` clauses and supported `spec` postconditions supply the evidence. The scanner can read signatures containing bounds, `where` clauses and other supported clauses without treating cancellation, preconditions or termination conditions as postconditions.

### Finding the type

Scan the project directory to include the crate root and its modules. For `mod types;` the scanner looks for `types.rt` or `types/mod.rt`. It follows explicit paths through `crate`, `self` and `super`, grouped imports, renamed imports and named re-exports. Inline modules supply types, but functions inside them are outside the scan. A direct file input reads nearby modules for context if its own directory contains `lib.rt` or `main.rt`. Otherwise that file is read in isolation. Only the requested file appears in a single-file report.

A type alias and its fields use the names visible where they were defined. Type arguments use the names visible where they were supplied. For example, if two modules both define `Ticket`, the `Ticket` in `Slot<Ticket>` belongs to the caller's scope. Ambiguous imports and missing or cyclic layouts cause skips. The scanner does not search unrelated crates by name or expand macros. A wildcard import can supply a type when every import source is resolved and exactly one supplies the name. Known enum globs leave unrelated prelude names available. Missing modules, transitive globs without an explicit binding and competing candidates prevent a match.

### Mutable state resolution

- A field holding a mutable reference has two endpoints. In `b.new.loan.old` the first suffix selects the final buffer and the last selects the value lent through that buffer. A clause for that path alone leaves `b.new.loan.new` unspecified. A whole-buffer equality applies to both endpoints.
- Leading lifetimes can be elided together. Trailing proof levels may be implicit. Required type and const arguments must still be present. Tuple fields retain their ordinal after restricted visibility such as `pub(crate)`.
- Qualified standard library paths and explicit imports let maps, sets, heaps, deques, `Arc`, `Rc`, `Mutex`, `UnsafeCell` and `NonNull` contribute one logical value each. The scanner checks the recognized path and arity. It does not inspect pointer targets or raw memory clauses. A declaration such as `extern "Rust" { type Handle; }` supplies one opaque `foreign` value. Functions inside the block stay outside the signature scan.
- Standard [cells](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/library/core/src/cell/plain_cell.rt#L13-L22) and [plain atomics](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/library/core/src/sync/atomic/plain.rt#L12-L36) expose `Unit`. The scanner omits paths for `Cell`, `OnceCell`, `RefCell` and these atomics. A reference to a surrounding record cannot establish the contents of a cell.
- An unsupported field still causes the complete signature to be skipped. A projection into an opaque value can remain unknown while its siblings are checked.

### Local Bazel dependencies

Use `--bazel` on a directory, a pair of directories or two Git revisions. A single file lacks workspace context. The library equivalent is `analyze_bazel_files` with paths relative to the workspace root.

The scanner recognizes a direct `rattle_library` or `rattle_binary` rule with a literal name and a literal list of dependencies. Multiple binary variants must share the same name before a dot and identical ordered dependencies. It also recognizes `printing_test` loaded directly from [the Rattle test harness](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/test-harness/defs.bzl#L26-L31). It expects `src/lib.rt` for libraries and `src/main.rt` for binaries. A label such as `//types:low` must match a library named `low` in `types/BUILD.bazel`. The shorthand `//types/low` requires a library named `low` in that package. The nearest `MODULE.bazel` anchors these labels, falling back to the scan root.

Only declared local dependencies may supply a type. Local modules take precedence. This analysis does not evaluate Starlark, run Bazel, enforce visibility rules or fetch remote repositories. Computed dependency lists, custom source layouts, inconsistent build variants, conflicting names and external labels cannot supply a reliable mapping. Review skipped signatures when a type is unresolved.

With `--bazel` a relative `.rt` symlink can name a module backed by a regular source already in the snapshot. The scanner reads only the link text and looks up the target in the existing source index. No external paths, chains or parent traversals after entering a subdirectory are accepted. A vendored file outside a crate uses its linked module context only when exactly one such context exists. The file is reported once at its regular path. Git comparisons use each revision’s link blobs, including changes to the link alone.

Git comparisons in this mode read every regular Rattle source and build descriptor in each revision. A build-only change can alter an unchanged function's output fields. This takes more work than the default comparison and an invalid unrelated source may prevent a full scan.

### Reading an output path

| Type or state | What a path means |
| --- | --- |
| Scalar, named record or specialized generic | `result`, `result.owner` or `result.item.owner` follows the resolved fields. |
| Tuple or tuple struct | Tuples of 2–12 items use `result.0`. Tuple structs use `result.field-0`. |
| Direct mutable argument | `b.new.item` is the final value of the item. |
| Returned reference | `result.now` tracks a shared reference. For a mutable loan, `result.old` and `result.new` track lending and write-back separately. |
| Abstract type parameter, associated type on a parameter, enum, array or slice | A whole-value path tracks explicit references to the value. It has no inferred internal fields. |
| Recognized containers | `Vec`, `Option`, `Result`, `Box`, `String`, `str` and `MaybeNan` are also whole values. |

Unit, ghost fields and `PhantomData` contribute no paths. Functions with no remaining output are skipped. Unresolved imports, raw memory clauses and unrecognized specifications cause skips. Trait method bodies fall outside the scan. Skip counts only include signatures the scanner encountered. Expansion stops after 32 levels, 4,096 leaves or 16,384 type visits per function.

## Abstract values and specifications

### Logical values

Rattle’s [model reference](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/docs/REFERENCE.md#invariants-and-models) describes the value visible in a clause. A recognized `Model` contributes one whole value at its path. For example, a field `bill.total` with a custom model produces `result.total`. Its storage fields are hidden. A direct equality on `result.total` counts as an equality. A projection below that logical value is unknown and does not affect an unrelated field such as `result.id`.

The scanner looks for `ghost Value` and a mapping named for the record or for each enum variant. For `Owns`, it looks for `Value`, `decode` and `definition`. A generic implementation must use distinct bound parameters for its type arguments. The scanner skips incomplete, specialized and conflicting recognized implementations. It cannot evaluate a ghost mapping, check its proof, infer a logical record's internal fields or verify ownership. An equality between logical values can allow a change in storage.

### Opaque returns

`impl Trait` results, including closures, futures and iterators, have one whole-value path per opaque component. For `(impl Clone, impl Fn() -> u8)`, those paths are `result.0` and `result.1`. A mutable `dyn Trait` argument exposes its final value. Recognized standard `fmt::Formatter`, `fmt::Result` and `object::RefDyn` types also receive whole-value checks.

Rattle distinguishes [members of the returned implementation](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/proving/statements/README.md#a-returned-impl-trait) from the returned value. The clause `result-Score.value result ≡ rank` mentions both. In `result-Suit.size ≡ 13` the scanner records the member and leaves `result` unmentioned. A missing reference can be intentional, especially for a returned callable. The scanner does not infer a closure body, an eventual future result or the properties of every yielded item.

### Contract forms

The [contract reference](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/proving/statements/README.md#contracts) describes how the predicates bind parameters. Supported forms include the following.

- `partial`, `total` and `total_if` triples supply their final postcondition lambda. The lambda must bind the call, each written parameter in order, and the result. An unused binder can be `_`. Nonstandard arities, helper-built triples and unsupported conjuncts are skipped.
- Top-level triples joined with `×` produce independent outcomes identified by their position and kind. A reference in one cannot fill an omission in another. Reordering triples can change these labels.
- A triple ending in `run ensures`, or a recognized `limited_to` wrapper around `this-clauses`, uses the written `ensures` clauses. An arbitrary spec cannot silently inherit those clauses.
- IO clauses introduce `io.new` for the final log. `ensures io` supplies postcondition evidence. `requires io` and `always io` cannot establish a final reference by themselves. A raw memory clause such as `ensures*` causes a skip.

## Outcomes and ambiguity

Conditions of the form `result.ok ≡ true → ...` or `state.new.status ≡ 0 → ...` select outcomes. Repeated conditions are grouped. Unconditional evidence applies to all recognized outcomes. Without a recognized guard the report uses one row for all returns. A missing branch that was never written cannot be inferred. Different selectors may overlap, so unresolved fields on those paths are marked unknown.

`s.new ≡ s.old` covers every recognized field of that record. An equality for a nested record covers only its descendants. A relation between two outputs is a mention. A whole-record predicate may leave fields unknown. If a field has several labels, the first applicable label in the [README table](../README.md#how-it-works) wins. This is a display convention, not a measure of logical strength.

The scanner tokenizes a subset of Rattle and AnTT. Use spaced operators, as in the examples. Whitespace can affect AnTT names. The scanner cannot evaluate ghost code, follow arbitrary proof terms, prove that an outcome is reachable or reconstruct all effects of the function body. It can produce both misses and false alarms.

## Conditional and quantified evidence

An implication whose premise tests an input can refer to an output on only some calls. A supported comparison or `specs.Predicate` applied to an input followed by a direct output equality gives the label `conditional`. The scanner also handles conjunctions of these implications. It keeps the input tests for each field in the existing outcome, without assuming that they cover every possible input. An unconditional equality still takes precedence.

For example, `specs.IsNan value → result ≡ 2047` promises an exponent under a condition. Turning unconditional evidence into conditional evidence or removing a recorded guard is a regression. Guards are compared syntactically. Rephrasing a guard can require review even if the two expressions are equivalent. A conditional reference alone does not trigger `--fail-on-gap`.

Two narrow quantified forms are recognized in written postconditions and supported spec triples.

- `(y : T) → y ≡ x → y ≡ result` gives an equality on the returned record and its tracked fields. The binder must be fresh and `x` must be a by-value input. Either equality may be reversed. Choosing `y` equal to `x` satisfies the premise.
- `(P : Bool → Type 0) → P flag → P result` mentions a single tracked result. The predicate must be the same on both sides. This label does not infer equality or distribute the predicate over hidden fields.

Extra hypotheses, shadowed binders, ambiguous output selectors and opaque whole-record predicates can still produce unknowns.

## Whole-record predicates

Run `rattle-cover analyze examples/ledger --specs`. The contract passes both versions of a ledger to [`Cleared`](../examples/ledger/specs/Lib.antt). With no definition available, the three final fields are unknown. Following the named arguments produces three different answers.

| Path | Label | Evidence in the definition |
| --- | --- | --- |
| `book.new.id` | preserved | `after.id ≡ before.id` |
| `book.new.balance` | mentioned | `after.balance ≡ 0` reads the final balance |
| `book.new.owner` | unmentioned | Neither conjunct refers to the owner |

The predicate pass only refines **unknown** paths under an expanded result or mutable post-state record. It reads written `ensures` clauses for all returns or for individual outcomes selected by a single field. Direct evidence takes priority. A mention inside a predicate does not establish its meaning. For instance, `length after.items ≡ length before.items` reads the items but does not preserve their contents.

- With `--specs`, use a crate or workspace directory containing `src/lib.rt` or `src/main.rt` and `specs/Lib.antt`. Local calls such as `specs.Cleared` can also follow public submodules. The scanner reads regular AnTT files under `specs/` within the snapshot. Symlinked specifications are skipped.
- Add `--bazel` to resolve explicit `from Rattle.pkg.specs.Check use Valid as P` or `use Rattle.pkg.specs.Check as C` imports in file-level ghost blocks and AnTT modules. The package must match the current target or a direct literal build dependency. Ambiguous names and missing edges remain unresolved.
- Supported declarations include public single equations returning `Type` with named arguments, [constructor cases](#pattern-matching-and-constructor-payloads) and record predicates with public fields. The scanner substitutes complete argument paths through conjunctions and nested predicate calls. It recognizes simple unary field selectors on either side of an equality. It assumes well-typed inputs and does no type checking or evaluation.
- Matching old and new projections of the same argument imply syntactic preservation, in either order. In `new ≡ record old { p.a = value }`, unchanged siblings are preserved if all overrides map to distinct, nonoverlapping paths. The update alone leaves `p.a` unknown.
- An opaque use of the entire record blocks omission findings for its descendants. Passing a nested record to an opaque predicate protects that subtree. Guarded reads do not establish unconditional references. At least one unconditional observation is required before inferring omissions. Overlapping patterns, ambiguous selectors, specification triples and complex arguments can prevent expansion. The pass limits recursion and the number of calls it follows.

In analysis JSON, `predicates` gives the source path, name and definition line for the expansion. The optional `resolved_unknowns` counts preserved, mentioned, conditional and unmentioned pairs recovered by this pass. These are totals for the current analysis. To measure changes between releases, compare the same field paths and outcomes. Both fields are absent when nothing changed. Predicate bodies stay out of reports. With `diff --specs`, editing a used definition can trigger review even when the caller and its labels are unchanged. Comment and line shifts alone do not trigger this check.

## Parameterized modules and guards

Run `rattle-cover analyze examples/queue --specs`. The [contract](../examples/queue/src/lib.rt) passes the original queue and the final queue to [`Clears`](../examples/queue/specs/Lib.antt). Its definition is inside an anonymous AnTT module.

```text
mod _ (before after : Queue) where
  abbrev pub SameOwner : Type 0
  SameOwner = after.owner ≡ before.owner

  abbrev pub Clears : Type 0
  Clears = SameOwner × (Valid before → Valid after)
```

Here `SameOwner` inherits the exact same two arguments as `Clears`. The scanner reports `q.new.owner` as preserved. The final count and limit are conditional on `Valid q.old`. Callers need that premise to rely on the constraint. A premise alone never establishes preservation.

The same distinction appears in Rattle’s [`hides_counters`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/codegen/optimizing/passes/simplify/src/steps/reshaping.rt#L58-L63). Its [`Stays` predicate](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/codegen/optimizing/passes/simplify/specs/Bounds/Lent.antt#L38-L39) preserves 59 paths directly. Of the 349 unknowns in v0.11, v0.12 identifies 15 conditional reads, finds no reference to 273 fields and leaves 61 unknown.

### How arguments are bound

- An external call supplies explicit module arguments first, followed by declaration arguments. A nested call inherits only the prefix of binders from shared enclosing blocks in the same file. Sibling blocks do not share arguments just because the parameter names match.
- Simple implicit groups in braces do not consume positional arguments. The scanner follows named forwarding equations when it can match the complete argument list, including trailing arguments. It also recognizes projected selector results such as `(tables_of w).edges` in equalities.
- A leaf passed to another predicate counts as a syntactic read. An opaque record argument protects its subtree from omission findings. A complex input can leave a separate, explicit equality usable. Repeated binders, local imports inside anonymous modules, ambiguous definitions, recursion and mismatched argument lists can prevent resolution.

### How to interpret a guard

A supported implication records a normalized premise with actual arguments substituted. This works inside predicates and when an `ensures` condition guards a predicate call. Chained tests and simple fresh quantifiers can qualify the conclusion. The scanner does not prove a premise true. In particular a premise can itself mention a final-state field.

The `conditions` map on a branch lists each recorded guard per conditional field. Stronger direct evidence takes precedence. Where an existing output selector such as `result ≡ false` partitions returns, only that outcome receives the corresponding consequent. Overlapping selectors stay outside this pass. A guard alone cannot expose an unmentioned sibling.

An unresolved higher-order call can still obscure evidence. For a simple fresh lambda binder the scanner protects the paths referenced by its body without inferring the meaning of the callback. Disjunctions, shadowing and unsupported binders can leave entire subtrees unknown. The [v0.12 field comparison](guard-coverage.md) measures the effect on the pinned upstream sources.

## Higher-order predicates and lambdas

Run `rattle-cover analyze examples/wallet --specs`. The [contract](../examples/wallet/src/lib.rt) passes `λ after. (after.owner ≡ w.old.owner) × specs.Empty after` and `w.new` to [`Check`](../examples/wallet/specs/Lib.antt). Substituting `w.new` for `after` exposes the owner equality. The call to `Empty` mentions the balance. The limit has no detected reference.

- **Application.** A parameter whose type ends in `Type` can accept a proposition or a predicate. The scanner follows named predicates, partial applications to simple paths, forwarded arguments and lambdas with positional, typed or curried binders. The declaration must actually apply the predicate or require the proposition. A callback used only as a premise gives no guarantee.
- **Scope.** A lambda keeps the bindings and imports where it was written. A named callback uses its own definition. Shadowed or repeated binders and incompatible arities can block resolution. An unresolved callback protects its captured output paths from omission findings.
- **Imports.** With `--bazel --specs`, explicit public member re-exports can cross declared modules. Imports need a unique destination. Private imports and cycles cannot supply a public definition. For the upstream `RattleLemmas` library the scanner follows a literal `logic` label and a matching `rattle_logic` library map in the same workspace. It reads regular `Lib.antt`, `Options.antt` and `Results.antt` files under `lemmas/src`. No build rules run.
- **Cases.** Two complementary equations must select their respective callbacks and pass their own payload for `Ok` and `Err`, or `some` and `none`. The absent case takes a proposition. The resolver follows wrappers such as `OnOk` through their definitions. It records conditions such as `result matches Ok` alongside enclosing premises. It never projects a constructor payload onto the enclosing result. A negated parenthesized premise stays in the displayed guard.
- **Limits.** The pass allows 16 nested expansion levels and 128 applied calls per outcome. A failed expansion supplies no partial evidence. Another conjunct can still establish a guarantee. Arbitrary pattern matching, computed callbacks and recursive or ambiguous definitions can leave fields unknown. The scanner assumes well-typed input and does no proof checking.

The [v0.13 comparison](callback-coverage.md) separates the public re-export checkpoint from the complete resolver.

## Pattern matching and constructor payloads

Run `rattle-cover analyze examples/counter --specs`. The [two equations](../examples/counter/specs/Lib.antt) constrain the limit only when the request is absent. With an unknown request, the scanner records the evidence under `requested matches none` or `requested matches some`. It keeps the original outcome and field inventory. If both cases reference a field, both conditions remain visible. Losing one of them is a regression.

- A public predicate can have 2–32 contiguous equations with the same arity and one constructor column. Each arm gets its own arguments, including the surrounding anonymous module parameters. The scanner also handles a simple `elim value [ ... ]` expression as a predicate body.
- Standard pairs include `some` and `none`, `Some` and `None`, `Ok` and `Err`, and `true` and `false`. Qualified names such as `Step.Done` and `Step.Enters` must share a prefix. The scanner assumes well-typed inputs. It does not infer exhaustiveness for custom types.
- An explicit constructor with simple path arguments selects its matching equation. For example, passing `(Ok x.new)` to a predicate with pattern `(Ok p)` lets `p.owner ≡ x.old.owner` establish preservation. An unknown constructor instead binds a symbolic payload. A guard can display `payload(result, Ok, 0)` for its first argument. The scanner never treats this as a field on `result`.
- Public record builders can package several arguments. For `both r s = record { r = r; s = s }`, projecting `.r` from `both a.new b.new` reaches only `a.new`. A member built by an opaque computation stays opaque. A separate simple member can still supply evidence. Named selectors such as `items_of` can also pass a path into another predicate.
- Repeated binders, overlapping cases, mixed constructor families, nested destructuring, catch-all alternatives and duplicate record members can prevent expansion. Wildcards may discard individual payloads or unrelated arguments. Unsupported calls cannot supply a preservation claim. The existing depth and call limits apply.

The [comparison](pattern-coverage.md) separates the initial pattern equations from the full build, including record projections and selector arguments.

## Local spec helpers

`--specs` pairs each `src/lib.rt` only with the same crate's `specs/Lib.antt` under the given directory or committed Git tree. It works alongside `--bazel`. Direct file arguments cannot load this extra context. For the Rust API, pass both paths in the input map to `analyze_files` or `analyze_bazel_files`.

For a clause like `specs.units result ≡ 1`, the scanner looks for a public unary helper from a local record to `ℕ`. The next nonempty line must be its single equation using `make` in field order. The right side may use names and a final addition of a numeral. Named arguments must appear on the right and count as mentions. Only an explicit wildcard exposes a missing field. A separate direct field equality can cover it.

This is a source-level use check. It does not evaluate recursive helpers or infer any particular value. The supported record has no type parameters, custom model or expanded nested fields. Missing, ambiguous or unsupported declarations keep the original evidence. The scanner skips symlinked helper files. Git comparisons with `--specs` check both full snapshots so an edited helper can change an unchanged caller's report.

## Ranking omissions

`analyze --triage` gives each `unmentioned` field on each outcome exactly one reason. Unknowns, skips and covered fields keep their usual labels. The first matching rule wins.

| Reason | Tier | What to check |
| --- | --- | --- |
| `other_outcome` | Priority | Another explicit outcome refers to this field. Check the asymmetry. Independent spec triples are excluded from this comparison. |
| `sibling_write` | Priority | The body assigns a different field of this mutable parameter and never names this one. Would callers benefit from a preservation promise? |
| `direct_write` | Review | The body can write this field. Check which changes callers may observe. |
| `no_postcondition` | Backlog | There is no explicit return postcondition and the body offered no specific lead for this field. |
| `partial_output` | Review | This outcome refers to another part of the same output. |
| `other_output` | Review | This outcome refers to a different output, such as the IO log. |
| `trait_member` | Review | The contract names an implementation member. This can be independent of the returned instance. |
| `postcondition` | Review | A postcondition exists without a clear output reference on this outcome. |

The body check looks for direct assignments such as `x.a = value` to a tracked top-level field. It ignores comments, literals, comparisons and compound assignments. A whole-parameter use, shadowing, a method call on the parameter itself or an unrecognized projection disables the hint for that parameter. A possible macro invocation disables body hints for the function. A read of a sibling also rules out a suggestion for that sibling. Nested paths, aliases and indirect writes are outside this heuristic.

An assignment can be conditional or unreachable. An unconditional `sibling_write` gap outside a custom spec can receive an example preservation clause. Check that the proposed equality is meaningful for the field type and intended on every return. The scanner never applies it. Body hints can change the ranking without affecting the written evidence or the diff.

`--fail-on-priority` implies triage and exits 1 for priority rows. `--triage --fail-on-gap` shows the short list and still exits 1 for **any** gap, including the backlog. The two exit policies are mutually exclusive. Use `--gaps-only` separately for the unranked list. Invalid invocations and scans with no supported functions exit 2.

## Predicate omissions

`survey --specs --omissions` selects pairs that were unknown before expanding a predicate and unmentioned afterwards **in the same analysis**. With `--json`, the top-level `predicate_omissions` object counts signals. Each affected file has a `predicate_omissions` array. Join by file, `function`, `declaration_line`, zero-based `outcome` and `field`. The outcome's `line` and `condition` are separate from the optional body `source_line`. Source lines start at one. Rust callers can use `Function::predicate_omissions()` or `survey::survey_detailed`. The [v0.14 comparison](omission-triage.md) selects a smaller set using a second analysis of the same sources.

Each pair gets its strongest observation. Only the first row below creates candidates. All other signals stay open.

| Signals in priority order | How to interpret them |
| --- | --- |
| `final_literal`, `final_length`, `final_some`, `error_restore` | A final top-level assignment on a single “all returns” outcome sets a decimal integer or boolean, records a sibling collection length (possibly via `checked::to_u32`), sets `Some(...)`, or puts back an entry `to_vec()` snapshot immediately before `Err(e)`. |
| `field_assignment` | An exact tracked path occurs on the left of an assignment, including some tuple and compound writes. This may be temporary or conditional. |
| `collection_edit` | A method name such as `push` or `extend_from_slice` suggests a mutation. The receiver and method contract require review. |
| `mutable_loan` | A direct `&mut` targets this path or an ancestor. A borrow can expose many fields without changing any of them. |
| `shared_projection` | A path through `.now.` lacks stronger evidence. The reference itself could change. |
| `no_local_write` | The scanner has no stronger signal. Return values can be constructed directly. |

The first three exit patterns reject explicit returns. Rollback allows early `return Ok(...)` and requires an otherwise unused local snapshot. Propagation via `?`, possible rebinding of a named root, nested functions and most macro calls block promotion. These are token checks. They cannot establish reachability, callee effects, aliasing, shared interior state or the semantics of constructors. A method call, write through an index or replacement of a whole record can escape detection. Evidence for ordinary writes and loans is local to the function and may not apply to every outcome.

`analyze --specs --triage` groups review-tier mutable fields with the last two signals in its text output. Existing priority decisions and more specific review patterns take precedence. The JSON findings retain all rows. Body hints never change coverage, comparisons or exit policies.

## Assessing review cases

Every review row gets one of three assessments. A **candidate** identifies a possible contract improvement. **Explained** records a reason why extending the contract might be inappropriate. **Open** means more information is needed. None suppresses a gap or affects the priority threshold. [See all eight cases](review.md).

The following observations require a single unconditional outcome outside custom specifications. They use the current file and skip unsupported shapes.

| Signal | Assessment | Required source pattern |
| --- | --- | --- |
| `guarded_update` | Candidate | One `if` with no alternative or surrounding statements assigns a by-value parameter to a tracked field. The guard is a boolean parameter, a simple comparison of the field and argument, or the same comparison through shared accessors on a local trait bound. |
| `returned_input` | Candidate | A direct record constructor initializes its fields from by-value arguments. An omitted field can receive a whole-field equality when it contains a single tracked leaf. |
| `derived_copy` | Candidate | The entire body returns `arg.clone()` for a shared input of the return type. A local record derives `Clone` and the missing field is a primitive. |
| `custom_clone_reset` | Explained | A derived clone contains a locally implemented clone. Its relation compares a different field, and its constructor explicitly initializes this field to zero. |
| `associated_constant` | Explained | A local returned trait has no receiver methods and declares a natural-number ghost constant. The single clause equates this member to a numeral. |

Other open rows use `io_only`, `dynamic_state` or `insufficient_evidence` to guide the next question. The scanner does no method dispatch, path execution, invariant reasoning or proof checking. Aliases, additional statements and indirect calls can prevent a match.

An explicit clause of the form `(x.new.a ≡ x.old.a) ⊎ (x.new.a ≡ value)` now counts as `mentioned` in either order. Both alternatives must name the same tracked path and the replacement must be a simple name. Other disjunctions remain opaque. Replacing unconditional preservation with this choice produces a regression.

## Comparing snapshots

Files match by relative path in directory and Git modes. Two supplied files are paired even if their names differ. Each snapshot has its own type index. Git mode reads committed regular `.rt` blobs in affected source trees, starting at the nearest enclosing `lib.rt` or `main.rt` directory. It compares changed files and any unchanged files whose analysis changed. For instance, adding a field in `types.rt` can expose an omission in `lib.rt` even if the contract text stayed the same. The filesystem scan skips `.git` and `target`. Source symlinks can supply module context with `--bazel`. A rename appears as a removal and an addition. Matching uses the qualified function name, guard and field path. A duplicate supported function name in one file is an error.

Unchanged evidence is quiet. Adding an unmentioned field to a new function or outcome counts as a regression. Restoring a reference counts as an improvement. A removed tracked item or newly opaque predicate requires review. If no field findings were emitted for a function, changes to its model definition, trait member references, whole-value scope, parsed signature or clause tokens still produce a review note. Comments, clause order and body-only edits are ignored. The comparison does not establish semantic compatibility or catch every edit within a function. In particular, it does not inspect attributes, arbitrary specification files or the proof build configuration.

## Machine-readable output

- `analyze --json` emits schema version 2. Each file has a path, supported functions with branches and field labels, and skipped signatures with reasons. The optional `whole_values` list on a function identifies paths with no internal field analysis. The summary counts `whole_value_outputs` once per function path. It counts unmentioned and unknown field/outcome pairs separately.
- v0.8 adds the field label `conditional`. The optional branch `conditions` map lists normalized guards by field. The optional function `spec_helper` contains the helper name and definition line in `specs/Lib.antt`. Consumers with a fixed set of labels should handle `conditional` in both analysis and diff reports.
- Optional `abstract_outputs` maps whole-value paths to `model`, `owns`, `impl_trait`, `dyn_trait`, `library`, `foreign` or `io_log`. The optional `trait_members` and `specs` arrays identify returned implementation members and supported spec forms. The summary counts `abstract_outputs` as a subset of whole values, `spec_functions` once per function and `unknown_only_functions` when every field label is unknown. Ghost definitions stay out of JSON.
- `analyze --triage --json` adds a top-level `triage` object with `priority`, `review` and `backlog` counts and a `findings` array ordered by tier. Each row contains `path`, `function`, `declaration_line`, outcome `line`, `condition`, `field`, `has_postcondition`, `tier` and `reason`. Assignment hints include `write_line` and may have a `suggestion`. The three counts sum to `summary.gaps`. Rust users can call `Function::triage()` for a single function.
- `triage.review_summary` counts `candidate`, `explained` and `open`. They sum to `triage.review`. Only review rows carry `assessment`, with `status`, `signal` and an optional supporting `source_line` in the same file. Where available, `suggestion` gives a proposed clause. Exit effects describe what to check without generating a clause.
- `diff --json` emits its own schema version 1. The root includes the input mode and names, summary and findings. Each finding includes a level, reason, path, function, condition, field, before and after labels, and old and new line numbers. Unavailable values are null. A line identifies the first matching guard, or the function declaration for unconditional evidence. Paths in a direct two-file comparison name the second input.
- Output is deterministic for identical inputs. Use the process exit code to check whether the command completed or the selected policy triggered. Invalid input can terminate before a JSON document is available.
