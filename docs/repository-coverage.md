# How much of Rattle can we review?

v0.9 surveyed every tracked `.rt` path in [Anthropic’s Rattle repository at `3237c1496b`](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56).
This includes compiler code, libraries, tests, third-party sources, examples and tools.
The scope excludes other languages. Bazel metadata and matching AnTT helpers supply context only.

**45,198 of 67,830 encountered signatures (66.6%)** yielded a report on at least one output.
Across the broader inventory of 78,897 named `fn` patterns, that share is **57.3%**.
These figures measure syntactic reach. They say nothing about proof success or the correctness of an implementation.

## Source inventory

Of 8,002 tracked paths, 359 are symlinks to regular sources already counted.
The scanner read all 7,643 regular files, including source directories named `target`.
7,641 produced reports and 5,952 contained at least one analyzed function.
Both failures are negative tests whose expected diagnostics flag unclosed braces.
Their contents are excluded from all signature and field counts.

- [`rattle/tests/errors/syntax.rt`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/errors/syntax.rt) and [`rattle/tests/errors/syntax.stderr`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/errors/syntax.stderr)
- [`rattle/tests/errors/tests/unread_text.rt`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/errors/tests/unread_text.rt) and [`rattle/tests/errors/tests/unread_text.stderr`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/tests/errors/tests/unread_text.stderr)

## What dependency information changes

| Inputs | Analyzed | Skipped | Pairs | Referenced | Conditional | Unmentioned | Unknown |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Source | 37,185 | 30,645 | 58,036 | 14,951 | 23 | 32,486 | 10,576 |
| Source + specs | 37,185 | 30,645 | 58,036 | 14,952 | 23 | 32,487 | 10,574 |
| Source + Bazel | 45,198 | 22,632 | 129,003 | 21,225 | 23 | 58,896 | 48,859 |
| All inputs | 45,198 | 22,632 | 129,003 | 21,226 | 23 | 58,897 | 48,857 |

With all inputs, the scanner analyzes 8,013 more signatures than with source alone.
Bazel resolution exposes many more record fields. This changes the denominator for field comparisons.
Adding local specification helpers on top of Bazel changes the number of unknown pairs by -2.
References change by +1 and unmentioned pairs by +1.

## Where coverage varies

All remaining figures use `--bazel --specs`. The table counts only successfully scanned files.
A file with types alone can still supply context for another file.

| Under `rattle/` | Files | With analysis | Named `fn` | Outside scan | Skipped | Analyzed | With postcondition | Pairs | Unknown | Unmentioned |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| compiler | 4,751 | 3,957 | 57,123 | 3,451 | 17,498 | 36,174 | 16,191 | 116,223 | 47,542 | 52,687 |
| tests | 1,243 | 808 | 5,905 | 1,751 | 1,686 | 2,468 | 451 | 2,878 | 15 | 2,380 |
| library | 1,045 | 663 | 11,759 | 5,266 | 2,172 | 4,321 | 3,092 | 6,128 | 616 | 1,694 |
| reference | 249 | 231 | 615 | 123 | 147 | 345 | 0 | 353 | 0 | 353 |
| third_party | 166 | 139 | 2,257 | 430 | 915 | 912 | 413 | 1,264 | 149 | 694 |
| examples | 118 | 97 | 620 | 22 | 64 | 534 | 436 | 1,321 | 535 | 259 |
| tools | 66 | 54 | 612 | 21 | 150 | 441 | 5 | 832 | 0 | 826 |
| bazel | 3 | 3 | 6 | 3 | 0 | 3 | 0 | 4 | 0 | 4 |

The lexer counts `fn` followed by a name and `(` or `<`, ignoring comments and quoted text.
The signature scan never reaches 11,067 of these patterns.
Examples include extern blocks, traits, trait implementations, inline modules and nested declarations.
Macro tokens and invalid test programs can also match. This is an estimate of scope, without compiler validation.

## Why signatures were skipped

Each of the 22,632 skipped signatures has one recorded reason.
The 4,324 signatures without a supported output include ordinary unit-returning functions with no mutable arguments.

| Reason | Signatures |
| --- | ---: |
| unsupported mutable type or model | 10,541 |
| unsupported result type or model | 5,497 |
| no supported result or mutable parameter | 4,324 |
| unresolved imported result type | 1,803 |
| raw memory contract | 209 |
| unsupported contract form | 72 |
| unrecognized spec contract | 67 |
| unsupported mutable parameter | 63 |
| unsupported signature or contract | 55 |
| ambiguous or unsupported IO log | 1 |

Three examples show where to start investigating these skips.

- [`joined_keys`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/codegen/optimizing/passes/simplify/tests/shapes/src/cases.rt#L20) takes `&mut Run`. The scanner cannot expand its final state.
- [`UnixStream::pair`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/library/third_party/rust/std/src/os/unix/net.rt#L50) returns two streams wrapped in `io::Result`. The output model is unsupported.
- [`shifted`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/codegen/optimizing/x86/select/src/vectors/lanes.rt#L49) returns `machine::Vreg`. The import remains unresolved with Bazel enabled.

## What the field counts mean

Of 129,003 field/outcome pairs, 80,146 (62.1%) have a classification beyond unknown.
That includes pairs without any reference.

- 20,588 analyzed functions have a recognized postcondition. 15,750 have at least one reference, and 12,774 have references on every tracked field and outcome.
- 4,331 functions yield only unknowns. Of 48,857 unknown pairs, 42,178 concern mutable state or IO. The compiler accounts for 47,542 unknowns across all output kinds.
- 46,914 of 58,897 unmentioned pairs come from functions without a recognized postcondition. The remaining 11,983 are candidates for closer inspection. Neither group is a defect count.

A pair is one output field on one modeled outcome. References include selectors, mentions, equalities and preservation.
Input-conditional evidence has its own column. Unknown means the scanner could not classify the evidence.
Large records and repeated outcomes can dominate the totals.

### Files with the most unknown pairs

| Source | Unknown | Total pairs |
| --- | ---: | ---: |
| [`rattle/compiler/backend/codegen/optimizing/homes/src/survey.rt`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/codegen/optimizing/homes/src/survey.rt) | 992 | 1,050 |
| [`rattle/compiler/backend/codegen/optimizing/ir/mid_flow/src/live.rt`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/codegen/optimizing/ir/mid_flow/src/live.rt) | 883 | 901 |
| [`rattle/compiler/elaborate/src/walk/functions.rt`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/elaborate/src/walk/functions.rt) | 844 | 864 |
| [`rattle/compiler/elaborate/src/walk/places.rt`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/elaborate/src/walk/places.rt) | 793 | 812 |
| [`rattle/compiler/elaborate/src/walk/calls.rt`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/elaborate/src/walk/calls.rt) | 755 | 773 |

A useful next step is to resolve more mutable types and inspect whole-record predicates.
For example, [`link`](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/compiler/backend/codegen/optimizing/homes/src/survey.rt#L211-L217)
uses `Keeps self.old self.new`. The predicate alone cannot tell the scanner which individual fields are preserved.
Treating every field as preserved would hide possible omissions.

[Reproduce this survey](validation.md#repository-survey) · [Interpret the JSON](analysis.md#repository-survey)
