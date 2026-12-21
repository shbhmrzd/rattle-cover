//! Rank omissions without changing the evidence used by strict checks or diffs.
//! Body observations are hints for review. They never establish preservation.
use crate::{review::Assessment, Evidence, Function, Words};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    Priority,
    Review,
    Backlog,
}

impl Tier {
    pub fn label(self) -> &'static str {
        match self {
            Self::Priority => "priority",
            Self::Review => "review",
            Self::Backlog => "backlog",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    OtherOutcome,
    SiblingWrite,
    DirectWrite,
    PartialOutput,
    OtherOutput,
    TraitMember,
    Postcondition,
    NoPostcondition,
}

impl Reason {
    pub fn tier(self) -> Tier {
        match self {
            Self::OtherOutcome | Self::SiblingWrite => Tier::Priority,
            Self::NoPostcondition => Tier::Backlog,
            _ => Tier::Review,
        }
    }

    pub fn explanation(self) -> &'static str {
        match self {
            Self::OtherOutcome => "Another outcome mentions this field",
            Self::SiblingWrite => "A sibling is assigned and this field is unused in the body",
            Self::DirectWrite => "The body assigns this field",
            Self::PartialOutput => "The contract mentions another part of this output",
            Self::OtherOutput => "The contract mentions a different output",
            Self::TraitMember => {
                "The contract names a trait member without referring to this value"
            }
            Self::Postcondition => "A postcondition exists without a clear output reference",
            Self::NoPostcondition => "No explicit return postcondition",
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Gap<'a> {
    pub line: usize,
    pub condition: &'a str,
    pub field: &'a str,
    pub tier: Tier,
    pub reason: Reason,
    pub has_postcondition: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub write_line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assessment: Option<Assessment>,
}

#[derive(Default, Debug, PartialEq)]
pub(crate) struct Hints {
    pub(crate) omissions: crate::omissions::Findings,
    pub(crate) assessments: BTreeMap<String, (Assessment, Option<String>)>,
    post: bool,
    // Each entry stores the reason and a supporting assignment line.
    state: BTreeMap<String, (Reason, usize)>,
}

#[derive(Default)]
struct Uses<'a> {
    names: BTreeSet<&'a str>,
    touched: BTreeSet<&'a str>,
    written: BTreeMap<&'a str, usize>,
    escaped: bool,
}

impl Hints {
    pub(crate) fn has_postcondition(&self) -> bool {
        self.post
    }

    pub(crate) fn collect(keys: &[String], post: bool, body: Words, lines: &[usize]) -> Self {
        let mut hints = Self {
            post,
            ..Self::default()
        };
        let mut roots: BTreeMap<&str, Uses> = BTreeMap::new();
        for path in keys {
            if let Some((root, field)) = path.split_once(".new.") {
                if root != "result" && !field.contains('.') {
                    roots.entry(root).or_default().names.insert(field);
                }
            }
        }
        if roots.is_empty() {
            return hints;
        }
        for (i, word) in body.iter().enumerate() {
            // A macro can capture names that do not appear at the call site.
            if *word == "!" && matches!(body.get(i + 1), Some(&"(" | &"[" | &"{")) {
                return hints;
            }
            let Some(uses) = roots.get_mut(word) else {
                continue;
            };
            // In other.x.field or module::x.field, x is not our parameter.
            if (i > 0 && body[i - 1] == ".") || (i >= 2 && body[i - 2..i] == [":", ":"]) {
                continue;
            }
            // Passing, rebinding or borrowing the entire value, or calling a
            // method on it, makes field-level conclusions too speculative.
            let [".", field, tail @ ..] = &body[i + 1..] else {
                uses.escaped = true;
                continue;
            };
            if !uses.names.contains(field) || tail.first() == Some(&"(") {
                uses.escaped = true;
                continue;
            }
            uses.touched.insert(field);
            if matches!(tail, ["=", rhs, ..] if !matches!(*rhs, "=" | ">" | ";")) {
                uses.written.entry(field).or_insert(lines[i]);
            }
        }
        for (root, uses) in roots {
            if uses.escaped {
                continue;
            }
            let Some(&first) = uses.written.values().min() else {
                continue;
            };
            for field in uses.names {
                let reason = match uses.written.get(field) {
                    Some(&line) => (Reason::DirectWrite, line),
                    None if !uses.touched.contains(field) => (Reason::SiblingWrite, first),
                    None => continue,
                };
                hints.state.insert(format!("{root}.new.{field}"), reason);
            }
        }
        hints
    }
}

fn evidence(value: Evidence) -> bool {
    !matches!(value, Evidence::Unknown | Evidence::Unmentioned)
}

fn root(field: &str) -> &str {
    field.split('.').next().unwrap_or(field)
}

impl Function {
    /// Return one ranked entry for every unmentioned field/outcome pair.
    pub fn triage(&self) -> Vec<Gap<'_>> {
        let mut out = Vec::new();
        let mut covered = BTreeSet::new();
        // Independent triples can have incompatible preconditions.
        if self.branches.len() > 1 && self.specs.len() <= 1 {
            for branch in &self.branches {
                for (field, &value) in &branch.fields {
                    if evidence(value) {
                        covered.insert(field);
                    }
                }
            }
        }
        for (ordinal, branch) in self.branches.iter().enumerate() {
            let roots: BTreeSet<_> = branch
                .fields
                .iter()
                .filter(|(_, value)| evidence(**value))
                .map(|(key, _)| root(key))
                .collect();
            for (field, &value) in &branch.fields {
                if value != Evidence::Unmentioned {
                    continue;
                }
                let write = self.hints.state.get(field);
                let reason = if covered.contains(field) {
                    Reason::OtherOutcome
                } else if let Some(&(reason, _)) = write {
                    reason
                } else if !self.hints.post {
                    Reason::NoPostcondition
                } else if roots.contains(root(field)) {
                    Reason::PartialOutput
                } else if !roots.is_empty() {
                    Reason::OtherOutput
                } else if root(field) == "result" && !self.trait_members.is_empty() {
                    Reason::TraitMember
                } else {
                    Reason::Postcondition
                };
                // Never suggest preservation for a field the body assigns.
                let suggestion = (reason == Reason::SiblingWrite
                    && self.specs.is_empty()
                    && branch.condition == "all returns")
                    .then(|| {
                        let old = field.replacen(".new.", ".old.", 1);
                        format!("ensures {{ {field} ≡ {old} }}")
                    });
                let observation = self.hints.assessments.get(field);
                let assessment = (reason.tier() == Tier::Review).then(|| {
                    observation
                        .map(|o| o.0)
                        .or_else(|| self.hints.omissions.get(&ordinal)?.get(field).copied())
                        .unwrap_or_else(|| Assessment::open(self, field, reason))
                });
                let suggestion = suggestion.or_else(|| observation.and_then(|o| o.1.clone()));
                out.push(Gap {
                    assessment,
                    field,
                    line: branch.line,
                    condition: &branch.condition,
                    reason,
                    tier: reason.tier(),
                    has_postcondition: self.hints.post,
                    write_line: write.filter(|(r, _)| *r == reason).map(|(_, line)| *line),
                    suggestion,
                });
            }
        }
        out
    }
}
