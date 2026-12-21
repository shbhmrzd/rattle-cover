//! Compare the evidence seen in two versions of a file. No logical
//! implication between predicates is assumed.
use crate::{Branch, Evidence, Function, Review};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Regression,
    Review,
    Improvement,
}

impl Level {
    pub fn label(self) -> &'static str {
        match self {
            Self::Regression => "regression",
            Self::Review => "review",
            Self::Improvement => "improvement",
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Finding {
    pub level: Level,
    pub path: String,
    pub function: String,
    pub condition: Option<String>,
    pub field: Option<String>,
    pub before: Option<Evidence>,
    pub after: Option<Evidence>,
    pub old_line: Option<usize>,
    pub new_line: Option<usize>,
    pub reason: &'static str,
}

#[derive(Default, Debug, Serialize)]
pub struct Summary {
    pub files_compared: usize,
    pub functions_before: usize,
    pub functions_after: usize,
    pub skipped_before: usize,
    pub skipped_after: usize,
    pub regressions: usize,
    pub review: usize,
    pub improvements: usize,
}

#[derive(Debug, Default, Serialize)]
pub struct Diff {
    pub summary: Summary,
    pub findings: Vec<Finding>,
}

// These are changes to *explicit evidence*. Do not derive a severity by
// comparing enum ordinals. Unknown is a limit of analysis, not a weaker claim.
fn classify(old: Option<Evidence>, new: Option<Evidence>) -> Option<(Level, &'static str)> {
    use Evidence::*;
    use Level::*;
    if old == new {
        return None;
    }
    Some(match (old, new) {
        (_, None) => (Review, "field no longer tracked"),
        (_, Some(Unknown)) => (Review, "cannot interpret the new condition"),
        (Some(Unknown), _) => (Review, "previous condition was opaque"),
        (_, Some(Unmentioned)) => (Regression, "no explicit reference on this outcome"),
        (None, Some(_)) => return None,
        (Some(Unmentioned), _) => (Improvement, "previously missing reference added"),
        (Some(Mentioned), Some(Conditional)) => (Regression, "reference is now conditional"),
        (Some(Conditional), Some(Mentioned)) => (Improvement, "reference no longer conditional"),
        (Some(Preserved), Some(Equality | Mentioned | Conditional)) => {
            (Regression, "explicit preservation no longer found")
        }
        (Some(Equality), Some(Mentioned | Conditional)) => {
            (Regression, "direct equality no longer found")
        }
        (Some(Mentioned | Conditional), Some(Equality | Preserved)) => {
            (Improvement, "direct equality added")
        }
        _ => (Review, "kind of evidence changed"),
    })
}

fn by_name(review: &Review) -> Result<BTreeMap<&str, &Function>, String> {
    let mut map = BTreeMap::new();
    for f in &review.functions {
        if map.insert(f.name.as_str(), f).is_some() {
            return Err(format!(
                "ambiguous function name {} at line {}",
                f.name, f.line
            ));
        }
    }
    Ok(map)
}

fn branches(f: Option<&Function>) -> BTreeMap<&str, &Branch> {
    f.into_iter()
        .flat_map(|f| &f.branches)
        .map(|b| (b.condition.as_str(), b))
        .collect()
}

impl Diff {
    fn add(&mut self, finding: Finding) {
        match finding.level {
            Level::Regression => self.summary.regressions += 1,
            Level::Review => self.summary.review += 1,
            Level::Improvement => self.summary.improvements += 1,
        }
        self.findings.push(finding);
    }

    /// Add one matched file pair. Use an empty review on the missing side of
    /// file additions/deletions. Names must be unique within each file.
    pub fn compare(&mut self, path: &str, old: &Review, new: &Review) -> Result<(), String> {
        let before = by_name(old)?;
        let after = by_name(new)?;
        self.summary.files_compared += 1;
        self.summary.functions_before += before.len();
        self.summary.functions_after += after.len();
        self.summary.skipped_before += old.skipped.len();
        self.summary.skipped_after += new.skipped.len();
        let names: BTreeSet<_> = before.keys().chain(after.keys()).copied().collect();
        for name in names {
            let a = before.get(name).copied();
            let b = after.get(name).copied();
            let row = |level, reason| Finding {
                level,
                reason,
                path: path.into(),
                function: name.into(),
                condition: None,
                field: None,
                before: None,
                after: None,
                old_line: a.map(|f| f.line),
                new_line: b.map(|f| f.line),
            };
            if b.is_none() {
                self.add(row(
                    Level::Review,
                    "function removed, renamed or no longer supported",
                ));
                continue;
            }
            let start = self.findings.len();
            let old_branches = branches(a);
            let new_branches = branches(b);
            for (guard, branch) in &old_branches {
                if !new_branches.contains_key(guard) {
                    self.add(Finding {
                        condition: Some((*guard).into()),
                        old_line: Some(branch.line),
                        ..row(Level::Review, "outcome removed or restructured")
                    });
                }
            }
            for (guard, target) in new_branches {
                let previous = old_branches.get(guard).copied();
                let old_fields = previous.into_iter().flat_map(|p| p.fields.keys());
                let keys: BTreeSet<_> = old_fields.chain(target.fields.keys()).collect();
                for field in keys {
                    let left = previous.and_then(|p| p.fields.get(field)).copied();
                    let right = target.fields.get(field).copied();
                    let lost = match (
                        previous.and_then(|b| b.conditions.get(field)),
                        target.conditions.get(field),
                    ) {
                        (Some(old), Some(new))
                            if left == Some(Evidence::Conditional) && left == right =>
                        {
                            old.difference(new).cloned().collect::<Vec<_>>()
                        }
                        _ => Vec::new(),
                    };
                    let change = if lost.is_empty() {
                        classify(left, right)
                    } else {
                        Some((Level::Regression, "input condition removed or changed"))
                    };
                    if let Some((level, reason)) = change {
                        self.add(Finding {
                            condition: Some(if lost.is_empty() {
                                guard.into()
                            } else {
                                format!("{guard} / removed {}", lost.join(", "))
                            }),
                            field: Some(field.clone()),
                            before: left,
                            after: right,
                            old_line: previous.map(|p| p.line),
                            new_line: Some(target.line),
                            ..row(level, reason)
                        });
                    }
                }
            }
            if let (Some(a), Some(b)) = (a, b) {
                if self.findings.len() == start && crate::helpers::changed(a, b) {
                    self.add(row(Level::Review, "referenced spec helper changed"));
                } else if self.findings.len() == start && crate::predicates::changed(a, b) {
                    self.add(row(Level::Review, "referenced record predicate changed"));
                } else if self.findings.len() == start && a.definitions != b.definitions {
                    self.add(row(Level::Review, "logical output model changed"));
                } else if self.findings.len() == start && a.trait_members != b.trait_members {
                    self.add(row(
                        Level::Review,
                        "returned trait member references changed",
                    ));
                } else if self.findings.len() == start
                    && (a.whole_values != b.whole_values
                        || a.abstract_outputs != b.abstract_outputs)
                {
                    self.add(row(Level::Review, "whole-value analysis scope changed"));
                } else if self.findings.len() == start && a.contract != b.contract {
                    self.add(row(
                        Level::Review,
                        "signature or clauses changed with the same field labels",
                    ));
                }
            }
        }
        Ok(())
    }
}
