//! Body observations for gaps exposed by expansion of a record predicate.
//! Never use these to derive a field label or an exit policy.
use crate::{
    evidence::in_tree,
    next,
    review::{Assessment, Signal},
    Function, Words,
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) type Findings = BTreeMap<usize, BTreeMap<String, Assessment>>;

#[derive(Debug, Serialize)]
pub struct Omission {
    pub function: String,
    pub declaration_line: usize,
    pub outcome: usize,
    pub line: usize,
    pub condition: String,
    pub field: String,
    #[serde(flatten)]
    pub assessment: Assessment,
}

impl Function {
    /// Only the pairs that moved from unknown to unmentioned during
    /// predicate expansion. The ordinal distinguishes identical outcomes.
    pub fn predicate_omissions(&self) -> impl Iterator<Item = Omission> + '_ {
        self.hints.omissions.iter().flat_map(move |(&index, gaps)| {
            let branch = &self.branches[index];
            gaps.iter().map(move |(field, &assessment)| Omission {
                function: self.name.clone(),
                declaration_line: self.line,
                outcome: index,
                line: branch.line,
                condition: branch.condition.clone(),
                field: field.clone(),
                assessment,
            })
        })
    }
}

pub(crate) fn context(key: &str) -> Assessment {
    let signal = if key.contains(".now.") {
        Signal::SharedProjection
    } else {
        Signal::NoLocalWrite
    };
    Assessment::new(signal, None)
}

// A final write can still be skipped by an early return or a propagation.
// A saved vector restored on Err has a separate, narrowly matched shape.
fn exit_signal(body: Words, start: usize, end: usize) -> Option<Signal> {
    let (prefix, rhs) = (&body[..start], &body[end..]);
    if start != 0 && !matches!(prefix.last(), Some(&";" | &"}")) {
        return None;
    }
    // Allow a standard matches! test but reject opaque macro calls,
    // nested returns in an assigned value and error propagation.
    if body.contains(&"?")
        || body.contains(&"yield")
        || body.contains(&"fn")
        || body.windows(2).enumerate().any(|(i, w)| {
            matches!(w, ["!", "(" | "[" | "{"]) && (i == 0 || body[i - 1] != "matches")
        })
    {
        return None;
    }
    if let ["=", saved, ";", "Err", "(", _error, ")"] = rhs {
        // The snapshot is taken before other effects. Reject rebinding,
        // other uses of the snapshot and early exits other than Ok.
        let lhs = &body[start..end];
        if let ["let", id, "=", rest @ ..] = prefix {
            if id == saved
                && *id != body[start]
                && rest.starts_with(lhs)
                && rest[lhs.len()..].starts_with(&[".", "to_vec", "(", ")", ";"])
                && prefix.iter().filter(|t| *t == id).count() == 1
                && prefix.iter().enumerate().all(|(i, t)| {
                    *t != "return"
                        || (prefix[i + 1..].starts_with(&["Ok", "("])
                            && matches!(prefix.get(next(prefix, i + 2)), Some(&"," | &";" | &"}")))
                })
            {
                return Some(Signal::ErrorRestore);
            }
        }
    }
    if body.contains(&"return") {
        return None;
    }
    match rhs {
        ["=", "Some", "(", _, .., ")", ";"] if next(rhs, 2) == rhs.len() - 1 => {
            Some(Signal::FinalSome)
        }
        ["=", v, ";"]
            if matches!(*v, "true" | "false") || v.bytes().all(|c| c.is_ascii_digit()) =>
        {
            Some(Signal::FinalLiteral)
        }
        ["=", root, ".", _field, ".", "len", "(", ")", ";"]
        | ["=", "checked", ":", ":", "to_u32", "(", root, ".", _field, ".", "len", "(", ")", ")", ";"]
            if *root == body[start] =>
        {
            Some(Signal::FinalLength)
        }
        _ => None,
    }
}

fn assignment(w: Words) -> bool {
    matches!(w,["=",v,..] if !matches!(*v,"="|">"))
        || matches!(w, ["+" | "-" | "*" | "/" | "%" | "&" | "|" | "^", "=", ..])
}

fn mutator(name: &str) -> bool {
    matches!(
        name,
        "push"
            | "pop"
            | "clear"
            | "remove"
            | "swap_remove"
            | "truncate"
            | "insert"
            | "append"
            | "extend"
            | "extend_from_slice"
            | "retain"
            | "take"
            | "replace"
            | "swap"
            | "drain"
            | "resize"
    )
}

fn rank(signal: Signal) -> u8 {
    match signal {
        Signal::FinalLiteral | Signal::FinalLength | Signal::FinalSome | Signal::ErrorRestore => 4,
        Signal::FieldAssignment => 3,
        Signal::CollectionEdit => 2,
        Signal::MutableLoan => 1,
        _ => 0,
    }
}

fn tuple_lhs(body: Words, open: usize) -> bool {
    if body[open] != "(" || (open > 0 && !matches!(body[open - 1], ";" | "{" | "}")) {
        return false;
    }
    let end = next(body, open);
    assignment(&body[end..]) && body[open + 1..end - 1].contains(&",")
}

/// Scan once per affected function. A local write is a reason to read
/// the contract, even if a helper also receives the whole root.
pub(crate) fn assess(f: &mut Function, w: Words, lines: &[usize]) {
    let gaps = &mut f.hints.omissions;
    if gaps.is_empty() || w.first() != Some(&"{") {
        return;
    }
    let body = &w[1..w.len() - 1];
    let roots: BTreeSet<String> = gaps
        .values()
        .flat_map(|g| g.keys())
        .filter_map(|k| k.split_once(".new."))
        .filter(|(root, _)| *root != "result" && *root != "io")
        .map(|(root, _)| root.to_string())
        .collect();
    if roots.is_empty() {
        return;
    }
    let single = f.branches.len() == 1 && f.branches[0].condition == "all returns";
    let mut stack = Vec::new();
    let mut ambiguous = BTreeSet::new();
    let mut i = 0;
    while i < body.len() {
        let start = i;
        let word = body[i];
        i += 1;
        if word == "!" && matches!(body.get(i), Some(&"(" | &"{" | &"[")) {
            i = next(body, i);
            continue;
        }
        match word {
            "(" | "[" | "{" => {
                stack.push(start);
                continue;
            }
            ")" | "]" | "}" => {
                stack.pop();
                continue;
            }
            _ => (),
        }
        if !roots.contains(word)
            || (start > 0 && body[start - 1] == ".")
            || (start >= 2 && body[start - 2..start] == [":", ":"])
        {
            continue;
        }
        if body.get(i) != Some(&".") && word != "self" {
            // Bare uses can bind a fresh name. Keep observations open.
            ambiguous.insert(word);
        }
        let mut path = format!("{word}.new");
        let mut method = None;
        while let [".", part, tail @ ..] = &body[i..] {
            if tail.first() == Some(&"(") {
                method = Some(*part);
                break;
            }
            if !part.starts_with(|c: char| c.is_alphanumeric() || c == '_') {
                break;
            }
            path.push('.');
            path.push_str(part);
            i += 2;
        }
        let borrowed = start >= 2 && body[start - 2..start] == ["&", "mut"];
        let signal = if borrowed {
            Signal::MutableLoan
        } else if method.is_some_and(mutator) {
            Signal::CollectionEdit
        } else if method.is_none() && assignment(&body[i..]) {
            if single && stack.is_empty() && !ambiguous.contains(word) {
                exit_signal(body, start, i).unwrap_or(Signal::FieldAssignment)
            } else {
                Signal::FieldAssignment
            }
        } else if method.is_none()
            && stack.last().is_some_and(|&open| tuple_lhs(body, open))
            && matches!(body.get(i), Some(&"," | &")"))
        {
            Signal::FieldAssignment
        } else {
            continue;
        };
        for outcomes in gaps.values_mut() {
            for (key, hint) in outcomes.iter_mut() {
                let observed = if key == &path {
                    signal
                } else if borrowed && in_tree(key, &path) {
                    Signal::MutableLoan
                } else {
                    continue;
                };
                if rank(observed) > rank(hint.signal) {
                    *hint = Assessment::new(observed, Some(lines[start + 1]));
                }
            }
        }
    }
}
