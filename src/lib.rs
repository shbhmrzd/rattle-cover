//! Syntactic review of explicit Rattle result projections, not a proof checker.
mod lexer;
use serde::Serialize;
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
    Selector,
}

impl Evidence {
    pub fn label(self) -> &'static str {
        match self {
            Self::Unmentioned => "unmentioned",
            Self::Unknown => "unknown",
            Self::Mentioned => "mentioned",
            Self::Equality => "equality",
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

fn primitive(t: &str) -> bool {
    matches!(
        t,
        "bool"
            | "u8"
            | "u16"
            | "u32"
            | "u64"
            | "u128"
            | "usize"
            | "i8"
            | "i16"
            | "i32"
            | "i64"
            | "i128"
            | "isize"
    )
}

fn shape(w: Words) -> Option<Vec<String>> {
    match w {
        [t] if primitive(t) => Some(vec!["result".into()]),
        ["(", parts @ .., ")"] if parts.contains(&",") => {
            let parts = parts.strip_suffix(&[","]).unwrap_or(parts);
            let mut fields = vec![];
            for (i, part) in parts.split(|t| *t == ",").enumerate() {
                if !matches!(part,[ty] if primitive(ty)) {
                    return None;
                }
                fields.push(format!("result.{i}"));
            }
            Some(fields)
        }
        _ => None,
    }
}

fn projection(w: Words) -> Option<String> {
    match outer(w) {
        ["result"] => Some("result".to_string()),
        ["result", ".", field] => Some(format!("result.{field}")),
        _ => None,
    }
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

// An unsupported predicate about a single projection must not hide gaps
// on unrelated fields. A reference to the entire tuple may affect them all.
fn references(fields: &mut Fields, term: Words, evidence: Evidence) {
    for (i, word) in term.iter().enumerate() {
        if *word != "result" {
            continue;
        }
        let len = if term.get(i + 1) == Some(&".") { 3 } else { 1 };
        let key = term.get(i..i + len).and_then(projection);
        match key {
            Some(k) if fields.contains_key(&k) => record(fields, &k, evidence),
            _ => uncertain(fields),
        }
    }
}

fn inspect(fields: &mut Fields, expr: Words) {
    let expr = outer(expr);
    if expr.is_empty() {
        uncertain(fields);
        return;
    }
    if expr.contains(&"⊎") || expr.contains(&"→") {
        references(fields, expr, Evidence::Unknown);
        return;
    }
    let mut start = 0;
    loop {
        let rest = &expr[start..];
        let end = find_top(rest, "×").unwrap_or(rest.len());
        let term = outer(&rest[..end]);
        references(fields, term, Evidence::Mentioned);
        // Only count simple, direct equalities. A cited field may still be
        // underconstrained, even when it occurs on one side of an equality.
        if let Some(pos) = find_top(term, "≡") {
            let (a, b) = (outer(&term[..pos]), outer(&term[pos + 1..]));
            for (lhs, rhs) in [(a, b), (b, a)] {
                if let Some(k) = projection(lhs) {
                    if !rhs.is_empty() && !rhs.contains(&"result") && !rhs.contains(&"≡") {
                        record(fields, &k, Evidence::Equality);
                    }
                }
            }
        }
        if end == rest.len() {
            break;
        }
        start += end + 1;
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

fn parse_fn(tokens: &lexer::Tokens, start: usize, review: &mut Review) -> Result<usize, String> {
    let w = &tokens.words;
    let line = tokens.lines[start];
    let Some(&name) = w.get(start + 1) else {
        return Err(format!("line {line}: missing function name"));
    };
    let skip = |why: &str| format!("{name} at line {line}: {why}");
    let mut i = start + 2;
    if w.get(i) != Some(&"(") {
        review.skipped.push(skip("unsupported signature"));
        return Ok(i);
    }
    i = next(w, i);
    if w.get(i) != Some(&"->") {
        review.skipped.push(skip("no explicit result"));
        return Ok(i);
    }
    i += 1;
    if i >= w.len() {
        return Err(skip("missing result type"));
    }
    let end = next(w, i);
    let Some(keys) = shape(&w[i..end]) else {
        review.skipped.push(skip("unsupported result type"));
        return Ok(end);
    };
    i = end;
    let mut clauses = vec![];
    while matches!(w.get(i), Some(&"ensures" | &"requires")) {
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
    review.functions.push(Function {
        name: name.into(),
        line,
        branches: evaluate(keys, &clauses, line),
    });
    Ok(next(w, i))
}

/// Review free functions at file scope. Nested items are intentionally skipped.
pub fn analyze(source: &str) -> Result<Review, String> {
    let tokens = lexer::lex(source)?;
    let mut review = Review {
        functions: vec![],
        skipped: vec![],
    };
    let mut i = 0;
    while i < tokens.words.len() {
        if tokens.words[i] == "fn" {
            i = parse_fn(&tokens, i, &mut review)?;
        } else {
            i = next(&tokens.words, i);
        }
    }
    Ok(review)
}
