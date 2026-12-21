//! Syntactic review of return values and mutable state in Rattle contracts.
mod bazel;
pub mod diff;
mod evidence;
mod helpers;
mod implication;
mod lexer;
mod modules;
pub mod omissions;
mod predicates;
pub use predicates::Predicate;
pub mod review;
mod shapes;
mod spec;
pub mod survey;
pub mod triage;
use evidence::{inspect, projection, references};
pub use helpers::Helper;
use modules::Index;
use serde::Serialize;
use shapes::{binder, type_end, Owner};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

#[derive(Debug, Serialize, PartialEq)]
pub struct Review {
    pub functions: Vec<Function>,
    pub skipped: Vec<String>,
}

#[derive(Debug, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AbstractKind {
    Model,
    Owns,
    ImplTrait,
    DynTrait,
    Library,
    Foreign,
    IoLog,
}

impl AbstractKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Model => "Model",
            Self::Owns => "Owns",
            Self::ImplTrait => "impl Trait",
            Self::DynTrait => "dyn Trait",
            Self::Library => "library value",
            Self::Foreign => "foreign value",
            Self::IoLog => "IO log",
        }
    }
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Function {
    pub name: String,
    pub line: usize,
    pub branches: Vec<Branch>,
    /// These projections track only the value, not a concrete internal layout.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub whole_values: BTreeSet<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub abstract_outputs: BTreeMap<String, AbstractKind>,
    /// Named members of the returned implementation are distinct from its value.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub trait_members: BTreeSet<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub specs: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spec_helper: Option<Helper>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub predicates: Vec<Predicate>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub resolved_unknowns: BTreeMap<String, usize>,
    #[serde(skip)]
    definitions: BTreeMap<String, Arc<str>>,
    #[serde(skip)]
    hints: triage::Hints,
    // Keep normalized clause text only for in-process comparison. Reports
    // should not embed arbitrary source literals or whole specifications.
    #[serde(skip)]
    contract: Vec<String>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Branch {
    pub condition: String,
    pub line: usize,
    pub fields: BTreeMap<String, Evidence>,
    /// Guards supporting conditional references, grouped by field.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub conditions: BTreeMap<String, BTreeSet<String>>,
}

#[derive(Debug, Serialize, PartialEq, Eq, PartialOrd, Ord, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Evidence {
    Unmentioned,
    Unknown,
    Conditional,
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
            Self::Conditional => "conditional",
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

fn evaluate(
    keys: &[String],
    params: Words,
    clauses: &[(usize, Words)],
    line: usize,
) -> Vec<Branch> {
    let mut base: Fields = keys
        .iter()
        .cloned()
        .map(|k| (k, Evidence::Unmentioned))
        .collect();
    let mut conditions = implication::Conditions::new();
    let mut guards: BTreeMap<String, Branch> = BTreeMap::new();
    let mut selectors = BTreeSet::new();
    for &(at, clause) in clauses {
        let clause = outer(clause);
        if implication::inspect(&mut base, &mut conditions, params, clause) {
            continue;
        }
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
            conditions: BTreeMap::new(),
            line: at,
            fields: base
                .keys()
                .map(|k| (k.clone(), Evidence::Unmentioned))
                .collect(),
        });
        record(&mut branch.fields, &key, Evidence::Selector);
        inspect(&mut branch.fields, &clause[pos + 1..]);
    }
    conditions.retain(|k, _| base[k] == Evidence::Conditional);
    if guards.is_empty() {
        return vec![Branch {
            condition: "all returns".into(),
            line,
            fields: base,
            conditions,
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
            if branch.fields[k] == Evidence::Conditional {
                branch.conditions.insert(k.clone(), conditions[k].clone());
            }
        }
    }
    guards.into_values().collect()
}

// Skip bounds, including braced level expressions, without reading a body.
fn qualifiers(w: Words, mut i: usize) -> usize {
    if !matches!(w.get(i), Some(&"where" | &"logic")) {
        return i;
    }
    while i < w.len() {
        match w[i] {
            "{" if i > 0 && w[i - 1] == "=" => i = next(w, i),
            "{" | ";" | "requires" | "ensures" | "spec" | "always" | "ghost" | "canceled"
            | "total_if" | "panics_only_if" => break,
            _ => i = next(w, i),
        }
    }
    i
}

fn parse_fn<'a>(
    tokens: &'a lexer::Tokens<'a>,
    start: usize,
    review: &mut Review,
    records: &Index<'a>,
    file: &str,
    owner: Option<Owner<'a>>,
    local: &review::Local,
) -> Result<usize, String> {
    let w = &tokens.words;
    let line = tokens.lines[start];
    let Some(&name) = w.get(start + 1) else {
        return Err(format!("line {line}: missing function name"));
    };
    // An alias or a constant can contain a function pointer, not a declaration.
    if name == "(" {
        return Ok(start + 1);
    }
    let name = owner.map_or_else(
        || name.to_string(),
        |o| format!("{}::{name}", o.path().concat()),
    );
    let skip = |why: &str| format!("{name} at line {line}: {why}");
    let (generics, mut i) =
        binder(w, start + 2).ok_or_else(|| skip("unclosed generic parameter list"))?;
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
        i = type_end(w, i).ok_or_else(|| skip("incomplete result type"))?;
        &w[start..i]
    } else {
        &[]
    };
    let mut outputs = match records.outputs(file, params, ret, owner, generics) {
        Ok(keys) => keys,
        Err(reason) => {
            let imported = records.unresolved_import(file, ret);
            let message = match imported {
                Some(path) => format!("unresolved imported result type {path}"),
                None => reason.to_owned(),
            };
            review.skipped.push(skip(&message));
            return Ok(i);
        }
    };
    i = qualifiers(w, i);
    let signature = w[start..i].join(" ");
    let mut contract = Vec::new();
    let mut clauses = vec![];
    let mut triples = Vec::new();
    let mut io = false;
    while matches!(
        w.get(i),
        Some(
            &"spec"
                | &"always"
                | &"ensures"
                | &"requires"
                | &"ghost"
                | &"total_if"
                | &"panics_only_if"
                | &"canceled"
        )
    ) {
        let clause_start = i;
        let kind = w[i];
        let at = tokens.lines[i];
        i += 1;
        if w.get(i) == Some(&"*") {
            review.skipped.push(skip("raw memory contract"));
            return Ok(i);
        }
        let is_io = w.get(i) == Some(&"io");
        io |= is_io;
        if (kind == "always" && !is_io) || (kind == "spec" && w.get(i) != Some(&"{")) {
            review.skipped.push(skip("unsupported contract form"));
            return Ok(i);
        }
        if kind == "ghost" && w.get(i + 1) == Some(&":") {
            i += 2;
        } else if w.get(i) != Some(&"{") {
            i += 1;
        }
        if w.get(i) != Some(&"{") {
            return Err(format!("line {at}: expected {kind} clause body"));
        }
        let end = next(w, i);
        contract.push(w[clause_start..end].join(" "));
        let body = &w[i + 1..end - 1];
        if kind == "ensures" {
            clauses.push((at, body));
        } else if kind == "spec" {
            let Some(parsed) = spec::parse(body, params).filter(|_| triples.is_empty()) else {
                review.skipped.push(skip("unrecognized spec contract"));
                return Ok(end);
            };
            triples.extend(parsed.into_iter().map(|t| (at, t)));
        }
        i = end;
    }
    if !matches!(w.get(i), Some(&"{" | &";")) {
        review
            .skipped
            .push(skip("unsupported signature or contract"));
        return Ok(i);
    }
    if io
        && (params.contains(&"io")
            || outputs
                .abstract_leaf("io.new", AbstractKind::IoLog)
                .is_none())
    {
        review.skipped.push(skip("ambiguous or unsupported IO log"));
        return Ok(i);
    }
    if outputs.keys.is_empty() {
        review
            .skipped
            .push(skip("no supported result or mutable parameter"));
        return Ok(i);
    }
    let Ok((branches, trait_members)) =
        spec::outcomes(&outputs.keys, params, &clauses, &triples, line)
    else {
        review
            .skipped
            .push(skip("spec does not delegate to written ensures"));
        return Ok(i);
    };
    contract.sort();
    contract.push(signature);
    let end = next(w, i);
    let post = !clauses.is_empty() || triples.iter().any(|(_, t)| t.post.is_some());
    let hints = triage::Hints::collect(&outputs.keys, post, &w[i..end], &tokens.lines[i..end]);
    let mut function = Function {
        spec_helper: None,
        predicates: vec![],
        resolved_unknowns: BTreeMap::new(),
        hints,
        contract,
        name,
        line,
        branches,
        trait_members,
        specs: triples.iter().map(|(_, t)| t.kind.to_string()).collect(),
        whole_values: outputs.whole,
        abstract_outputs: outputs.abstract_outputs,
        definitions: outputs.definitions,
    };
    records.apply_helper(file, ret, &clauses, &mut function);
    records
        .predicates
        .refine(file, params, &clauses, &mut function);
    omissions::assess(&mut function, &w[i..end], &tokens.lines[i..end]);
    local.inspect(
        &mut function,
        params,
        ret,
        &clauses,
        i,
        owner.map_or(generics, |o| o.params),
    );
    review.functions.push(function);
    Ok(end)
}

fn inherent<'a>(w: Words<'a>, start: usize) -> Option<(Owner<'a>, usize)> {
    let (params, i) = binder(w, start + 1)?;
    let end = type_end(w, i)?;
    let body = qualifiers(w, end);
    if w.get(body) != Some(&"{") {
        return None;
    }
    Some((
        Owner {
            ty: &w[i..end],
            params,
        },
        body,
    ))
}

fn scan<'a>(
    tokens: &'a lexer::Tokens<'a>,
    file: &str,
    records: &Index<'a>,
    mut named_sites: Option<&mut usize>,
) -> Result<Review, String> {
    let w = &tokens.words;
    let local = review::Local::new(tokens);
    let mut review = Review {
        functions: vec![],
        skipped: vec![],
    };
    let mut visit = |at: usize, owner| {
        if let Some(n) = named_sites.as_deref_mut() {
            *n += usize::from(survey::named_fn(&w[at..]));
        }
        parse_fn(tokens, at, &mut review, records, file, owner, &local)
    };
    let mut i = 0;
    while i < w.len() {
        if w[i] == "impl" {
            if let Some((owner, body)) = inherent(w, i) {
                let end = next(w, body);
                if records.declared(file, owner.path()) {
                    let mut j = body + 1;
                    while j < end - 1 {
                        j = if w[j] == "fn" {
                            visit(j, Some(owner))?
                        } else {
                            next(w, j)
                        };
                    }
                }
                i = end;
                continue;
            }
        }
        i = if w[i] == "fn" {
            visit(i, None)?
        } else {
            next(w, i)
        };
    }
    Ok(review)
}

/// Review a snapshot. Keys are slash-separated relative source paths.
/// Only modules connected by declarations can share types. Supply files under
/// specs/ to opt in to local predicates and record pattern helpers.
pub fn analyze_files(
    sources: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, Review>, String> {
    analyze_snapshot(
        sources,
        bazel::Dependencies::default(),
        &BTreeMap::new(),
        None,
    )
}

/// Resolve literal local Bazel dependencies inside one source snapshot.
/// Include BUILD.bazel and MODULE.bazel entries alongside the .rt files.
pub fn analyze_bazel_files(
    sources: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, Review>, String> {
    analyze_bazel_with_aliases(sources, &BTreeMap::new())
}

/// Supply additional module names for regular sources in the same snapshot.
/// Aliases share tokens and contribute no extra reports.
pub fn analyze_bazel_with_aliases(
    sources: &BTreeMap<String, String>,
    aliases: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, Review>, String> {
    analyze_snapshot(sources, bazel::connections(sources), aliases, None)
}

fn analyze_snapshot(
    sources: &BTreeMap<String, String>,
    deps: bazel::Dependencies,
    aliases: &BTreeMap<String, String>,
    mut survey: Option<&mut survey::Survey>,
) -> Result<BTreeMap<String, Review>, String> {
    let mut tokens = BTreeMap::new();
    let mut helpers = BTreeMap::new();
    for (file, src) in sources {
        if let Some(root) = file.strip_suffix("specs/Lib.antt") {
            if root.is_empty() || root.ends_with('/') {
                let entry = format!("{root}src/lib.rt");
                if sources.contains_key(&entry) {
                    helpers.insert(entry, helpers::parse(src));
                }
                continue;
            }
        }
        if matches!(
            file.rsplit('/').next(),
            Some("BUILD.bazel" | "MODULE.bazel")
        ) {
            continue;
        }
        if file.ends_with(".antt") {
            continue;
        }
        match lexer::lex(src) {
            Ok(t) => {
                tokens.insert(file.clone(), t);
            }
            Err(e) => match &mut survey {
                Some(report) => {
                    report.errors.insert(file.clone(), e);
                }
                None => return Err(format!("{file}: {e}")),
            },
        }
    }
    let mut words: BTreeMap<_, _> = tokens
        .iter()
        .map(|(k, t)| (k.clone(), t.words.as_slice()))
        .collect();
    for (alias, target) in aliases {
        if let Some(t) = tokens.get(target) {
            words.entry(alias.clone()).or_insert(t.words.as_slice());
        }
    }
    let mut index = Index::build(&words, deps);
    index.helpers = helpers;
    index.predicates = predicates::Catalog::build(sources, &words, &index);
    // A vendored source outside a crate can have exactly one use as a
    // module. Resolve names there, keeping the original path in reports.
    let mut contexts = BTreeMap::new();
    for (alias, target) in aliases {
        if tokens.contains_key(target)
            && !tokens.contains_key(alias)
            && !index.in_crate(target)
            && index.in_crate(alias)
        {
            contexts
                .entry(target)
                .and_modify(|slot| *slot = None)
                .or_insert(Some(alias));
        }
    }
    let mut reviews = BTreeMap::new();
    for (file, t) in &tokens {
        let mut visited = 0;
        let context = contexts.get(file).copied().flatten().unwrap_or(file);
        let result = scan(t, context, &index, survey.is_some().then_some(&mut visited));
        match (result, &mut survey) {
            (Ok(review), Some(report)) => report.record(file, &t.words, review, visited),
            (Err(e), Some(report)) => {
                report.errors.insert(file.clone(), e);
            }
            (Ok(review), None) => {
                reviews.insert(file.clone(), review);
            }
            (Err(e), None) => return Err(format!("{file}: {e}")),
        }
    }
    Ok(reviews)
}

/// Analyze one isolated file without loading other sources.
pub fn analyze(source: &str) -> Result<Review, String> {
    let tokens = lexer::lex(source)?;
    let files = BTreeMap::from([("lib.rt".into(), tokens.words.as_slice())]);
    let index = Index::build(&files, bazel::Dependencies::default());
    scan(&tokens, "lib.rt", &index, None)
}
