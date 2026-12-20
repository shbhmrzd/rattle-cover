//! Syntactic review of return values and mutable state in Rattle contracts.
pub mod diff;
mod evidence;
mod lexer;
mod shapes;
use evidence::{inspect, projection, references};
use serde::Serialize;
use shapes::Records;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Serialize)]
pub struct Review {
    pub functions: Vec<Function>,
    pub skipped: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Function {
    pub name: String,
    pub line: usize,
    pub branches: Vec<Branch>,
    // Keep normalized clause text only for in-process comparison. Reports
    // should not embed arbitrary source literals or whole specifications.
    #[serde(skip)]
    contract: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Branch {
    pub condition: String,
    pub line: usize,
    pub fields: BTreeMap<String, Evidence>,
}

#[derive(Debug, Serialize, PartialEq, Eq, PartialOrd, Ord, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Evidence {
    Unmentioned,
    Unknown,
    Mentioned,
    Equality,
    Preserved,
    Selector,
}

impl Evidence {
    pub fn label(self) -> &'static str {
        match self {
            Self::Unmentioned => "unmentioned",
            Self::Unknown => "unknown",
            Self::Mentioned => "mentioned",
            Self::Equality => "equality",
            Self::Preserved => "preserved",
            Self::Selector => "selector",
        }
    }
}

type Words<'a> = &'a [&'a str];

// Lexing has already checked the delimiters. Return the position after a group.
fn next(w: Words, i: usize) -> usize {
    if !matches!(w[i], "(" | "[" | "{") {
        return i + 1;
    }
    let mut depth = 0;
    for (offset, t) in w[i..].iter().enumerate() {
        match *t {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => {
                depth -= 1;
                if depth == 0 {
                    return i + offset + 1;
                }
            }
            _ => (),
        }
    }
    w.len()
}

fn outer(mut w: Words<'_>) -> Words<'_> {
    while w.first() == Some(&"(") && next(w, 0) == w.len() {
        w = &w[1..w.len() - 1];
    }
    w
}

fn find_top(w: Words, op: &str) -> Option<usize> {
    let mut i = 0;
    while i < w.len() {
        if w[i] == op {
            return Some(i);
        }
        i = next(w, i);
    }
    None
}

type Fields = BTreeMap<String, Evidence>;

fn record(fields: &mut Fields, field: &str, value: Evidence) {
    if let Some(old) = fields.get_mut(field) {
        *old = (*old).max(value);
    }
}

fn uncertain(fields: &mut Fields) {
    for old in fields.values_mut() {
        *old = (*old).max(Evidence::Unknown);
    }
}

fn evaluate(keys: Vec<String>, clauses: &[(usize, Words)], line: usize) -> Vec<Branch> {
    let mut base: Fields = keys
        .into_iter()
        .map(|k| (k, Evidence::Unmentioned))
        .collect();
    let mut guards: BTreeMap<String, Branch> = BTreeMap::new();
    let mut selectors = BTreeSet::new();
    for &(at, clause) in clauses {
        let clause = outer(clause);
        let Some(pos) = find_top(clause, "→") else {
            inspect(&mut base, clause);
            continue;
        };
        let guard = outer(&clause[..pos]);
        let Some((v, lhs)) = guard
            .split_last()
            .and_then(|(v, left)| left.strip_suffix(&["≡"]).map(|lhs| (*v, lhs)))
        else {
            references(&mut base, clause, Evidence::Unknown);
            continue;
        };
        let Some(key) = projection(lhs).filter(|k| base.contains_key(k)) else {
            references(&mut base, clause, Evidence::Unknown);
            continue;
        };
        if !(matches!(v, "true" | "false") || v.bytes().all(|b| b.is_ascii_digit())) {
            references(&mut base, clause, Evidence::Unknown);
            continue;
        }
        selectors.insert(key.clone());
        let condition = format!("{key} ≡ {v}");
        let branch = guards.entry(condition.clone()).or_insert_with(|| Branch {
            condition,
            line: at,
            fields: base
                .keys()
                .map(|k| (k.clone(), Evidence::Unmentioned))
                .collect(),
        });
        record(&mut branch.fields, &key, Evidence::Selector);
        inspect(&mut branch.fields, &clause[pos + 1..]);
    }
    if guards.is_empty() {
        return vec![Branch {
            condition: "all returns".into(),
            line,
            fields: base,
        }];
    }
    // Overlapping guards on different selectors cannot be treated as
    // alternatives. Do not report omissions for such cases.
    if selectors.len() > 1 {
        uncertain(&mut base);
    }
    for branch in guards.values_mut() {
        for (k, v) in &base {
            record(&mut branch.fields, k, *v);
        }
    }
    guards.into_values().collect()
}

fn parse_fn(
    tokens: &lexer::Tokens,
    start: usize,
    review: &mut Review,
    records: &Records,
    owner: Option<&str>,
) -> Result<usize, String> {
    let w = &tokens.words;
    let line = tokens.lines[start];
    let Some(&name) = w.get(start + 1) else {
        return Err(format!("line {line}: missing function name"));
    };
    let name = owner.map_or_else(|| name.to_string(), |ty| format!("{ty}::{name}"));
    let skip = |why: &str| format!("{name} at line {line}: {why}");
    let mut i = start + 2;
    // Generic inputs need no type resolution if all outputs are concrete.
    // Keep the declared names to avoid resolving a shadowed type as a record.
    let binder_start = i;
    if w.get(i) == Some(&"<") {
        let mut depth = 1;
        i += 1;
        while i < w.len() && depth > 0 {
            match w[i] {
                "<" => depth += 1,
                ">" => depth -= 1,
                _ => {}
            }
            i = next(w, i);
        }
        if depth != 0 {
            return Err(skip("unclosed generic parameter list"));
        }
    }
    let binder = &w[binder_start..i];
    if w.get(i) != Some(&"(") {
        review.skipped.push(skip("unsupported signature"));
        return Ok(i);
    }
    let end = next(w, i);
    let params = &w[i + 1..end - 1];
    i = end;
    let ret = if w.get(i) == Some(&"->") {
        i += 1;
        if i >= w.len() {
            return Err(skip("missing result type"));
        }
        let start = i;
        i = next(w, i);
        &w[start..i]
    } else {
        &[]
    };
    let keys = match records.outputs(params, ret, owner, binder) {
        Ok(keys) => keys,
        Err(reason) => {
            review.skipped.push(skip(reason));
            return Ok(i);
        }
    };
    let signature = w[start..i].join(" ");
    let mut contract = Vec::new();
    let mut clauses = vec![];
    while matches!(w.get(i), Some(&"ensures" | &"requires")) {
        let clause_start = i;
        let kind = w[i];
        let at = tokens.lines[i];
        i += 1;
        if w.get(i) == Some(&"*") || w.get(i) == Some(&"io") {
            review.skipped.push(skip("memory or IO contract"));
            return Ok(i);
        }
        if w.get(i) != Some(&"{") {
            i += 1;
        }
        if w.get(i) != Some(&"{") {
            return Err(format!("line {at}: expected {kind} clause body"));
        }
        let end = next(w, i);
        contract.push(w[clause_start..end].join(" "));
        if kind == "ensures" {
            clauses.push((at, &w[i + 1..end - 1]));
        }
        i = end;
    }
    if !matches!(w.get(i), Some(&"{" | &";")) {
        review
            .skipped
            .push(skip("unsupported signature or contract"));
        return Ok(i);
    }
    contract.sort();
    contract.push(signature);
    review.functions.push(Function {
        contract,
        name,
        line,
        branches: evaluate(keys, &clauses, line),
    });
    Ok(next(w, i))
}

/// Review top-level functions and simple inherent impls of local records.
pub fn analyze(source: &str) -> Result<Review, String> {
    let tokens = lexer::lex(source)?;
    let w = &tokens.words;
    let records = Records::collect(w);
    let mut review = Review {
        functions: vec![],
        skipped: vec![],
    };
    let mut i = 0;
    while i < w.len() {
        match &w[i..] {
            ["impl", owner, "{", ..] if records.local(owner) => {
                let end = next(w, i + 2);
                let mut j = i + 3;
                while j < end - 1 {
                    if w[j] == "fn" {
                        j = parse_fn(&tokens, j, &mut review, &records, Some(owner))?;
                    } else {
                        j = next(w, j);
                    }
                }
                i = end;
            }
            ["fn", ..] => i = parse_fn(&tokens, i, &mut review, &records, None)?,
            _ => i = next(w, i),
        }
    }
    Ok(review)
}
