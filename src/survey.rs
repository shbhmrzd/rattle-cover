//! Repository inventory. Counts cover syntactic evidence, never proof success.
use crate::{Evidence, Review, Words};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Default)]
pub struct Survey {
    pub files: BTreeMap<String, File>,
    pub errors: BTreeMap<String, String>,
}

#[derive(Debug, Serialize)]
pub struct File {
    pub counts: Counts,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<String>,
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
        for f in review.functions {
            let post = f.hints.has_postcondition();
            counts.with_postcondition += usize::from(post);
            let before = counts.referenced;
            let mut all_unknown = true;
            let mut all_referenced = true;
            for (key, evidence) in f.branches.iter().flat_map(|b| &b.fields) {
                counts.field_outcomes += 1;
                all_unknown &= *evidence == Evidence::Unknown;
                match evidence {
                    Evidence::Unmentioned => {
                        counts.unmentioned += 1;
                        counts.unmentioned_without_postcondition += usize::from(!post);
                    }
                    Evidence::Unknown => {
                        counts.unknown += 1;
                        counts.unknown_state += usize::from(
                            key.split('.').nth(1) == Some("new") && !key.starts_with("result."),
                        );
                    }
                    Evidence::Conditional => counts.conditional += 1,
                    Evidence::Mentioned
                    | Evidence::Equality
                    | Evidence::Selector
                    | Evidence::Preserved => {
                        counts.referenced += 1;
                        continue;
                    }
                }
                all_referenced = false;
            }
            counts.with_reference += usize::from(counts.referenced > before);
            counts.unknown_only += usize::from(all_unknown);
            counts.fully_referenced += usize::from(all_referenced);
        }
        self.files.insert(
            path.to_owned(),
            File {
                counts,
                skipped: review.skipped,
            },
        );
    }
}

/// Inventory an in-memory snapshot. Pass BUILD files only when Bazel resolution
/// is desired and include sibling specs/Lib.antt files to enable helper lookup.
pub fn survey_files(sources: &BTreeMap<String, String>, bazel: bool) -> Result<Survey, String> {
    let mut report = Survey::default();
    let deps = if bazel {
        crate::bazel::connections(sources)
    } else {
        Default::default()
    };
    crate::analyze_snapshot(sources, deps, Some(&mut report))?;
    Ok(report)
}
