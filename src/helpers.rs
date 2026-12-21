//! Optional, local field-use evidence from a crate's specs/Lib.antt.
//! Read only a single-equation record pattern. Never evaluate helper code.
use crate::{
    lexer,
    modules::{Body, Index},
    Evidence, Function, Words,
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, PartialEq, Serialize)]
pub struct Helper {
    pub name: String,
    pub line: usize,
    #[serde(skip)]
    definition: String,
}

pub(crate) struct Pattern {
    record: String,
    used: Vec<bool>,
    line: usize,
    definition: String,
}

pub(crate) type Table = BTreeMap<String, Pattern>;

fn name(s: &str) -> bool {
    s.starts_with(char::is_alphabetic) && s.chars().all(|c| c.is_alphanumeric() || c == '_')
}

// No lexical binders or other equations. A named pattern variable must
// occur on the right. Only an explicit wildcard can expose an omission.
fn equation(record: &str, line: usize, words: Words) -> Option<Pattern> {
    let [_, "(", "make", rest @ ..] = words else {
        return None;
    };
    let close = rest.iter().position(|t| *t == ")")?;
    let args = &rest[..close];
    let ["=", rhs @ ..] = &rest[close + 1..] else {
        return None;
    };
    let terms = match rhs {
        [prefix @ .., "+", n] if n.bytes().all(|c| c.is_ascii_digit()) => prefix,
        _ => rhs,
    };
    if terms.is_empty() || !terms.iter().all(|t| name(t) && *t != "λ") {
        return None;
    }
    let mut bound = BTreeSet::new();
    let mut used = vec![];
    for &arg in args {
        if arg != "_" && (!name(arg) || !bound.insert(arg) || !terms.contains(&arg)) {
            return None;
        }
        used.push(arg != "_");
    }
    if bound.is_empty() {
        return None;
    }
    Some(Pattern {
        record: record.into(),
        used,
        line,
        definition: words.join(" "),
    })
}

pub(crate) fn parse(src: &str) -> Table {
    let mut table = Table::new();
    let Ok(tokens) = lexer::lex(src) else {
        return table;
    };
    let mut rows = vec![];
    let mut start = 0;
    while let Some(&line) = tokens.lines.get(start) {
        let mut end = start + 1;
        while tokens.lines.get(end) == Some(&line) {
            end += 1;
        }
        rows.push((line, &tokens.words[start..end]));
        start = end;
    }
    // Match a declaration immediately followed by its one-line definition.
    // Reject overloaded names, alternate equations and ambiguous patterns.
    let mut seen = BTreeMap::new();
    for &(_, row) in &rows {
        let id = match row {
            ["pub", id, ":", ..] | [id, ..] if *id != "pub" => *id,
            _ => continue,
        };
        *seen.entry(id).or_insert(0) += 1;
    }
    // An equation that continues on a more deeply indented line may bind
    // additional names. Do not treat a partial first line as the whole RHS.
    let indent: Vec<_> = src
        .lines()
        .map(|line| line.len() - line.trim_start().len())
        .collect();
    for (index, pair) in rows.windows(2).enumerate() {
        let (_, ["pub", helper, ":", record, "→", "ℕ"]) = pair[0] else {
            continue;
        };
        let (line, words) = pair[1];
        if rows
            .get(index + 2)
            .is_some_and(|(next, _)| indent.get(*next - 1) > indent.get(line - 1))
        {
            continue;
        }
        if !name(helper) || words.first() != Some(helper) || seen.get(helper) != Some(&2) {
            continue;
        }
        if let Some(pattern) = equation(record, line, words) {
            table.insert((*helper).into(), pattern);
        }
    }
    table
}

impl<'a> Index<'a> {
    pub(crate) fn apply_helper(
        &self,
        file: &str,
        ret: Words<'a>,
        clauses: &[(usize, Words)],
        f: &mut Function,
    ) -> Option<()> {
        let [ty] = ret else { return None };
        if !f.specs.is_empty() {
            return None;
        }
        let table = self.helpers.get(file)?;
        // Allow a separate direct field equality to close an exposed gap,
        // but never reinterpret an unknown contributed by another predicate.
        let mut selected = None;
        for &(_, term) in clauses {
            match term {
                ["specs", ".", helper, "result", "≡", n]
                    if selected.is_none() && n.bytes().all(|c| c.is_ascii_digit()) =>
                {
                    selected = Some(*helper);
                }
                ["result", ".", field, "≡", value]
                    if name(field)
                        && *value != "result"
                        && (name(value) || value.bytes().all(|c| c.is_ascii_digit())) => {}
                _ => return None,
            }
        }
        let helper = selected?;
        let pattern = table.get(helper)?;
        let (scope, Some(decl), resolved) = self.lookup(file, &[*ty])? else {
            return None;
        };
        let Body::Record(fields) = &decl.body else {
            return None;
        };
        if pattern.record != *ty
            || scope != file
            || resolved != *ty
            || !decl.params.is_empty()
            || fields.len() != pattern.used.len()
            || self.model(file, resolved).is_some()
        {
            return None;
        }
        let [branch] = &mut f.branches[..] else {
            return None;
        };
        let paths: Vec<_> = fields
            .iter()
            .map(|(key, _)| format!("result.{key}"))
            .collect();
        if paths.iter().any(|k| {
            !matches!(
                branch.fields.get(k),
                Some(Evidence::Unknown | Evidence::Equality)
            )
        }) || paths.iter().collect::<BTreeSet<_>>().len() != paths.len()
        {
            return None;
        }
        for (key, used) in paths.into_iter().zip(&pattern.used) {
            if branch.fields[&key] != Evidence::Unknown {
                continue;
            }
            branch.fields.insert(
                key,
                if *used {
                    Evidence::Mentioned
                } else {
                    Evidence::Unmentioned
                },
            );
        }
        f.spec_helper = Some(Helper {
            name: helper.to_string(),
            line: pattern.line,
            definition: pattern.definition.clone(),
        });
        Some(())
    }
}

pub(crate) fn changed(a: &Function, b: &Function) -> bool {
    a.spec_helper.as_ref().map(|h| &h.definition) != b.spec_helper.as_ref().map(|h| &h.definition)
}
