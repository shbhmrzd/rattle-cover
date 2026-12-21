//! Repository inventory. Counts cover syntactic evidence, never proof success.
use crate::{Evidence, Review, Words};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Default)]
pub struct Survey {
    pub files: BTreeMap<String, File>,
    pub errors: BTreeMap<String, String>,
    include_signatures: bool,
    include_omissions: bool,
}

#[derive(Debug, Serialize)]
pub struct File {
    pub counts: Counts,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub signatures: Vec<Signature>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub predicate_omissions: Vec<crate::omissions::Omission>,
}

/// An analyzed declaration and its evidence, without implementation text.
#[derive(Debug, Serialize)]
pub struct Signature {
    pub name: String,
    pub line: usize,
    pub postcondition: bool,
    pub referenced: usize,
    pub conditional: usize,
    pub unmentioned: usize,
    pub unknown: usize,
    pub state_pairs: usize,
    pub state_referenced: usize,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub resolved_unknowns: BTreeMap<String, usize>,
}

#[derive(Debug, Default, Serialize)]
pub struct Counts {
    pub named_fn_tokens: usize,
    pub outside_scope: usize,
    pub analyzed: usize,
    pub skipped: usize,
    pub no_output: usize,
    pub with_postcondition: usize,
    pub with_reference: usize,
    pub unknown_only: usize,
    pub fully_referenced: usize,
    pub field_outcomes: usize,
    pub referenced: usize,
    pub conditional: usize,
    pub unknown: usize,
    pub unknown_state: usize,
    pub unmentioned: usize,
    pub unmentioned_without_postcondition: usize,
}

impl Counts {
    pub fn add(&mut self, other: &Self) {
        self.named_fn_tokens += other.named_fn_tokens;
        self.outside_scope += other.outside_scope;
        self.analyzed += other.analyzed;
        self.skipped += other.skipped;
        self.no_output += other.no_output;
        self.with_postcondition += other.with_postcondition;
        self.with_reference += other.with_reference;
        self.unknown_only += other.unknown_only;
        self.fully_referenced += other.fully_referenced;
        self.field_outcomes += other.field_outcomes;
        self.referenced += other.referenced;
        self.conditional += other.conditional;
        self.unknown += other.unknown;
        self.unknown_state += other.unknown_state;
        self.unmentioned += other.unmentioned;
        self.unmentioned_without_postcondition += other.unmentioned_without_postcondition;
    }
}

pub(crate) fn named_fn(words: Words) -> bool {
    matches!(words, ["fn", name, "(" | "<", ..]
        if name.starts_with(|c: char| c.is_alphabetic() || c == '_'))
}

impl Survey {
    pub(crate) fn record(&mut self, path: &str, words: Words, review: Review, visited: usize) {
        // Independent lexical inventory. Includes trait bodies, inline modules,
        // nested declarations and macro tokens which the analyzer can skip.
        let named_fn_tokens = words.windows(3).filter(|w| named_fn(w)).count();
        let mut counts = Counts {
            named_fn_tokens,
            outside_scope: named_fn_tokens - visited,
            analyzed: review.functions.len(),
            skipped: review.skipped.len(),
            no_output: review
                .skipped
                .iter()
                .filter(|s| s.ends_with(": no supported result or mutable parameter"))
                .count(),
            ..Counts::default()
        };
        let mut signatures = Vec::new();
        let mut predicate_omissions = Vec::new();
        for f in review.functions {
            if self.include_omissions {
                predicate_omissions.extend(f.predicate_omissions());
            }
            let post = f.hints.has_postcondition();
            counts.with_postcondition += usize::from(post);
            let mut sig = Signature {
                name: f.name,
                line: f.line,
                postcondition: post,
                referenced: 0,
                conditional: 0,
                unknown: 0,
                unmentioned: 0,
                state_pairs: 0,
                state_referenced: 0,
                resolved_unknowns: f.resolved_unknowns,
            };
            for (key, evidence) in f.branches.iter().flat_map(|b| &b.fields) {
                counts.field_outcomes += 1;
                let state = !key.starts_with("result.") && key.split('.').nth(1) == Some("new");
                sig.state_pairs += usize::from(state);
                match evidence {
                    Evidence::Unmentioned => sig.unmentioned += 1,
                    Evidence::Unknown => {
                        sig.unknown += 1;
                        counts.unknown_state += usize::from(state);
                    }
                    Evidence::Conditional => sig.conditional += 1,
                    Evidence::Mentioned
                    | Evidence::Equality
                    | Evidence::Selector
                    | Evidence::Preserved => {
                        sig.referenced += 1;
                        sig.state_referenced += usize::from(state);
                    }
                }
            }
            counts.referenced += sig.referenced;
            counts.unmentioned += sig.unmentioned;
            counts.unknown += sig.unknown;
            counts.conditional += sig.conditional;
            if !post {
                counts.unmentioned_without_postcondition += sig.unmentioned;
            }
            counts.with_reference += usize::from(sig.referenced > 0);
            counts.unknown_only +=
                usize::from(sig.referenced + sig.unmentioned + sig.conditional == 0);
            counts.fully_referenced +=
                usize::from(sig.unknown + sig.unmentioned + sig.conditional == 0);
            if self.include_signatures {
                signatures.push(sig);
            }
        }
        self.files.insert(
            path.to_owned(),
            File {
                counts,
                skipped: review.skipped,
                signatures,
                predicate_omissions,
            },
        );
    }
}

/// Inventory an in-memory snapshot. Pass BUILD files only when Bazel resolution
/// is desired and include sibling specs/Lib.antt files to enable helper lookup.
pub fn survey_files(sources: &BTreeMap<String, String>, bazel: bool) -> Result<Survey, String> {
    survey_with_aliases(sources, bazel, &BTreeMap::new(), false)
}

/// Index aliases without counting extra files. Optionally retain per-function evidence totals.
pub fn survey_with_aliases(
    sources: &BTreeMap<String, String>,
    bazel: bool,
    aliases: &BTreeMap<String, String>,
    include_signatures: bool,
) -> Result<Survey, String> {
    survey_detailed(sources, bazel, aliases, include_signatures, false)
}

/// Include per-pair omission evidence only when requested. Large
/// repositories can have many thousands of such paths.
pub fn survey_detailed(
    sources: &BTreeMap<String, String>,
    bazel: bool,
    aliases: &BTreeMap<String, String>,
    include_signatures: bool,
    include_omissions: bool,
) -> Result<Survey, String> {
    let mut report = Survey {
        include_signatures,
        include_omissions,
        ..Survey::default()
    };
    let deps = if bazel {
        crate::bazel::connections(sources)
    } else {
        Default::default()
    };
    crate::analyze_snapshot(sources, deps, aliases, Some(&mut report))?;
    Ok(report)
}
