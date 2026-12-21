//! Trace explicit post-state projections through local AnTT predicates.
//! A whole record passed to an opaque call stays unknown on that subtree.
mod parse;

use crate::{
    evidence::{in_tree, mark_tree, preserved, references},
    find_top,
    modules::Index,
    next, outer, Evidence, Fields, Function, Words,
};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

#[derive(Debug, PartialEq, Clone, Serialize)]
pub struct Predicate {
    pub path: String,
    pub name: String,
    pub line: usize,
    #[serde(skip)]
    definition: Arc<str>,
}

pub(crate) fn changed(a: &Function, b: &Function) -> bool {
    let signature = |p: &Predicate| (p.path.clone(), p.name.clone(), p.definition.clone());
    a.predicates
        .iter()
        .map(signature)
        .ne(b.predicates.iter().map(signature))
}

fn ident(s: &str) -> bool {
    s.starts_with(char::is_alphabetic)
        && s.chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '\'')
}

struct Definition<'a> {
    params: Vec<&'a str>,
    terms: Vec<Vec<&'a str>>,
    origin: Predicate,
    accessor: bool,
}

enum Import<'a> {
    Member(String, &'a str),
    Module(String),
}
type Imports<'a> = BTreeMap<&'a str, Option<Import<'a>>>;
#[derive(Default)]
struct Module<'a> {
    defs: BTreeMap<&'a str, Definition<'a>>,
    imports: Imports<'a>,
    children: BTreeSet<&'a str>,
}

struct Scope<'a> {
    lib: String,
    imports: Imports<'a>,
}

#[derive(Default)]
pub(crate) struct Catalog<'a> {
    specs: BTreeMap<String, Module<'a>>,
    scopes: BTreeMap<String, Scope<'a>>,
}

fn child(parent: &str, name: &str) -> String {
    if let Some(prefix) = parent.strip_suffix("/Lib.antt") {
        format!("{prefix}/{name}.antt")
    } else {
        format!("{}/{name}.antt", parent.trim_end_matches(".antt"))
    }
}

impl<'a> Catalog<'a> {
    pub fn build(
        sources: &'a BTreeMap<String, String>,
        files: &BTreeMap<String, Words<'a>>,
        index: &Index,
    ) -> Self {
        let mut catalog = Self::default();
        for (path, src) in sources {
            if !path.ends_with(".antt") {
                continue;
            }
            let Some((dir, _)) = path.rsplit_once("specs/") else {
                continue;
            };
            if !(dir.is_empty() || dir.ends_with('/')) {
                continue;
            }
            let mut root = format!("{dir}src/lib.rt");
            if !files.contains_key(&root) {
                root = format!("{dir}src/main.rt")
            }
            if !files.contains_key(&root) {
                continue;
            }
            if let Some(m) = parse::parse(path, src, &root, &index.dependencies) {
                catalog.specs.insert(path.clone(), m);
            }
        }
        if catalog.specs.is_empty() {
            return catalog;
        }
        for (file, w) in files {
            let Some(root) = index.root(file) else {
                continue;
            };
            let Some(dir) = parse::package(root) else {
                continue;
            };
            let mut imports = Imports::new();
            let mut i = 0;
            while i < w.len() {
                if w[i..].starts_with(&["ghost", "{"]) {
                    let end = next(w, i + 1);
                    parse::import(&w[i + 2..end - 1], root, &index.dependencies, &mut imports);
                    i = end;
                } else {
                    i = next(w, i);
                }
            }
            catalog.scopes.insert(
                file.clone(),
                Scope {
                    lib: format!("{dir}specs/Lib.antt"),
                    imports,
                },
            );
        }
        catalog
    }

    fn definition(&self, path: &str, name: &str) -> Option<&Definition<'a>> {
        let (dir, tail) = path.rsplit_once("specs/")?;
        let mut parent = format!("{dir}specs/Lib.antt");
        if tail != "Lib.antt" {
            for part in tail.strip_suffix(".antt")?.split('/') {
                if !self.specs.get(&parent)?.children.contains(part) {
                    return None;
                }
                parent = child(&parent, part);
            }
        }
        let m = self.specs.get(path)?;
        if m.imports.contains_key(name) {
            return None;
        }
        m.defs.get(name)
    }

    fn qualified<'b>(&self, base: &str, mut w: Words<'b>) -> Option<(&Definition<'a>, Words<'b>)> {
        let mut path = base.to_owned();
        while let [".", part, tail @ ..] = w {
            if !ident(part) {
                return None;
            }
            if tail.first() != Some(&".") {
                return Some((self.definition(&path, part)?, tail));
            }
            path = child(&path, part);
            w = tail;
        }
        None
    }

    fn imported<'b>(
        &self,
        imports: &Imports,
        w: Words<'b>,
    ) -> Option<(&Definition<'a>, Words<'b>)> {
        let (name, rest) = w.split_first()?;
        match imports.get(name)?.as_ref()? {
            Import::Module(path) => self.qualified(path, rest),
            Import::Member(path, decl) => Some((self.definition(path, decl)?, rest)),
        }
    }

    fn direct<'b>(&self, scope: &Scope, w: Words<'b>) -> Option<(&Definition<'a>, Words<'b>)> {
        if let ["specs", rest @ ..] = w {
            if scope.imports.contains_key("specs") {
                return None;
            }
            self.qualified(&scope.lib, rest)
        } else {
            self.imported(&scope.imports, w)
        }
    }

    fn nested<'b>(
        &self,
        src: &Predicate,
        env: &Env,
        w: Words<'b>,
    ) -> Option<(&Definition<'a>, Words<'b>)> {
        let (name, rest) = w.split_first()?;
        if env.contains_key(name) {
            return None;
        }
        let m = &self.specs[&src.path];
        if m.imports.contains_key(name) {
            if m.defs.contains_key(name) {
                return None;
            }
            self.imported(&m.imports, w)
        } else {
            Some((self.definition(&src.path, name)?, rest))
        }
    }

    pub fn refine(&self, file: &str, clauses: &[(usize, Words)], f: &mut Function) {
        let Some(scope) = self.scopes.get(file) else {
            return;
        };
        let [branch] = &mut f.branches[..] else {
            return;
        };
        if !f.specs.is_empty()
            || branch.condition != "all returns"
            || !branch.fields.values().any(|v| *v == Evidence::Unknown)
        {
            return;
        }
        let mut expansion = Expansion::default();
        let mut untouched = vec![];
        let mut roots = BTreeSet::new();
        for &(_, clause) in clauses {
            for term in conjuncts(clause) {
                let Some((def, args)) = self
                    .direct(scope, term)
                    .and_then(|(d, w)| Some((d, arguments(w, None, &branch.fields)?)))
                else {
                    untouched.push(term);
                    continue;
                };
                let candidates: Vec<_> = args
                    .iter()
                    .filter(|path| {
                        let mut parts = path.split('.');
                        let output = parts.next() == Some("result") || parts.next() == Some("new");
                        output
                            && !branch.fields.contains_key(*path)
                            && branch
                                .fields
                                .iter()
                                .any(|(k, v)| *v == Evidence::Unknown && in_tree(k, path))
                    })
                    .collect();
                if def.accessor || candidates.is_empty() || args.len() != def.params.len() {
                    untouched.push(term);
                    continue;
                }
                if self
                    .expand(def, &args, &mut expansion, &branch.fields, 0)
                    .is_none()
                {
                    return;
                }
                roots.extend(candidates.into_iter().cloned());
            }
        }
        if roots.is_empty() {
            return;
        }
        let mut refined: Fields = branch
            .fields
            .keys()
            .map(|k| (k.clone(), Evidence::Unmentioned))
            .collect();
        for term in untouched {
            references(&mut refined, term, Evidence::Unknown);
            if term.contains(&"λ") {
                for root in &roots {
                    if term.contains(&root.split('.').next().unwrap()) {
                        mark_tree(&mut refined, root, Evidence::Unknown);
                    }
                }
            }
        }
        let mut observed = BTreeSet::new();
        for (path, value) in expansion.reads {
            if refined.contains_key(&path) || refined.keys().any(|key| in_tree(key, &path)) {
                let label = if value == Evidence::Mentioned && !refined.contains_key(&path) {
                    Evidence::Unknown
                } else {
                    value
                };
                mark_tree(&mut refined, &path, label);
                if value != Evidence::Unknown {
                    observed.extend(roots.iter().filter(|r| in_tree(&path, r)).cloned());
                }
            } else if let Some((_, v)) = refined.iter_mut().find(|(k, _)| in_tree(&path, k)) {
                *v = (*v).max(Evidence::Unknown);
            } else if let Some(root) = roots.iter().find(|r| in_tree(&path, r)) {
                // The projected field was not part of the tracked layout.
                mark_tree(&mut refined, root, Evidence::Unknown);
            }
        }
        for (key, v) in &mut branch.fields {
            if *v == Evidence::Unknown
                && refined[key] != Evidence::Unknown
                && observed.iter().any(|r| in_tree(key, r))
            {
                *v = refined[key];
                *f.resolved_unknowns.entry(v.label().to_owned()).or_default() += 1;
            }
        }
        if !f.resolved_unknowns.is_empty() {
            f.predicates = expansion.used.into_values().collect();
        }
    }

    fn expand(
        &self,
        def: &Definition,
        args: &[String],
        out: &mut Expansion,
        fields: &Fields,
        depth: usize,
    ) -> Option<()> {
        if depth >= 12 || out.calls >= 128 || args.len() != def.params.len() {
            return None;
        }
        out.calls += 1;
        let src = &def.origin;
        out.note(src);
        let env: Env = def
            .params
            .iter()
            .copied()
            .zip(args.iter().map(String::as_str))
            .collect();
        for expr in &def.terms {
            for term in conjuncts(expr) {
                term.first()?;
                if let Some((inner, tail)) =
                    self.nested(src, &env, term).filter(|(d, _)| !d.accessor)
                {
                    if let Some(actual) = arguments(tail, Some(&env), fields) {
                        self.expand(inner, &actual, out, fields, depth + 1)?;
                        continue;
                    }
                }
                // Only substitute a fully applied selector as a complete
                // side of equality. A higher-order use can read more.
                if let Some(at) = find_top(term, "≡") {
                    let projection = |expr: Words| {
                        let w = outer(expr);
                        let (p, n) = path(w, Some(&env))?;
                        if n == w.len() {
                            return Some((p, None));
                        }
                        let (selector, rest) =
                            self.nested(src, &env, w).filter(|(d, _)| d.accessor)?;
                        let arg = outer(rest);
                        let (actual, n) = path(arg, Some(&env))?;
                        if n != arg.len() {
                            return None;
                        }
                        let formal = Env::from([(selector.params[0], actual.as_str())]);
                        let (field, _) = path(&selector.terms[0], Some(&formal))?;
                        Some((field, Some(&selector.origin)))
                    };
                    if let (Some((a, sa)), Some((b, sb))) =
                        (projection(&term[..at]), projection(&term[at + 1..]))
                    {
                        for origin in [sa, sb].into_iter().flatten() {
                            out.note(origin)
                        }
                        for (new, old) in [(&a, &b), (&b, &a)] {
                            let read = if preserved(new, old) {
                                Evidence::Preserved
                            } else {
                                Evidence::Mentioned
                            };
                            out.read(new.to_owned(), read);
                        }
                        continue;
                    }
                }
                out.inspect(term, &env, fields)?;
            }
        }
        Some(())
    }
}

type Env<'a> = BTreeMap<&'a str, &'a str>;

fn conjuncts<'a>(mut w: Words<'a>) -> impl Iterator<Item = Words<'a>> {
    std::iter::from_fn(move || {
        if w.is_empty() {
            return None;
        }
        w = outer(w);
        let split = if ["→", "⊎", "λ", "let", "where", "match", "if", "case"]
            .iter()
            .any(|op| find_top(w, op).is_some())
        {
            None
        } else {
            find_top(w, "×")
        };
        let end = split.unwrap_or(w.len());
        let term = outer(&w[..end]);
        w = w.get(end + 1..).unwrap_or_default();
        Some(term)
    })
}

// Substitute only complete projection roots. In particular, a field named
// "old" must never be captured by an argument of the same name.
fn path(w: Words, env: Option<&Env>) -> Option<(String, usize)> {
    let &head = w.first()?;
    if !ident(head) && !head.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut value = match env {
        Some(vars) => vars.get(head).copied().unwrap_or("#"),
        None => head,
    }
    .to_owned();
    let mut end = 1;
    while let [".", field, ..] = &w[end..] {
        if !ident(field) && !field.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        value.push('.');
        value.push_str(field);
        end += 2;
    }
    Some((value, end))
}

fn arguments(mut w: Words, env: Option<&Env>, fields: &Fields) -> Option<Vec<String>> {
    let mut args = vec![];
    while !w.is_empty() {
        // Opaque, parenthesized inputs still occupy one slot. Never lose
        // a tracked argument hidden inside such an expression.
        if w[0] == "(" {
            let end = next(w, 0);
            let inner = outer(&w[..end]);
            if let Some((p, _)) = path(inner, env).filter(|(_, n)| *n == inner.len()) {
                args.push(p);
            } else {
                if inner.is_empty()
                    || inner.iter().any(|t| match env {
                        Some(e) => e.contains_key(t),
                        None => {
                            *t == "result" || fields.keys().any(|k| k.split('.').next() == Some(t))
                        }
                    })
                {
                    return None;
                }
                args.push("#".to_owned());
            }
            w = &w[end..];
            continue;
        }
        let (arg, n) = path(w, env)?;
        args.push(arg);
        w = &w[n..];
    }
    Some(args)
}

#[derive(Default)]
struct Expansion {
    calls: usize,
    reads: Fields,
    used: BTreeMap<(String, String), Predicate>,
}

impl Expansion {
    fn note(&mut self, src: &Predicate) {
        self.used
            .entry((src.path.clone(), src.name.clone()))
            .or_insert_with(|| src.clone());
    }
    fn read(&mut self, path: String, evidence: Evidence) {
        let label = self.reads.entry(path).or_insert(Evidence::Unmentioned);
        *label = (*label).max(evidence);
    }

    // In "new ≡ record old { x = ... }", the RHS can depend on any
    // output. Credit only the fields copied unchanged from the same input.
    fn copied(&mut self, w: Words, env: &Env, fields: &Fields) -> Option<()> {
        let at = find_top(w, "≡")?;
        let (new, n) = path(&w[..at], Some(env))?;
        let rhs = outer(&w[at + 1..]).strip_prefix(&["record"])?;
        let (old, end) = path(rhs, Some(env))?;
        if at != n
            || !preserved(&new, &old)
            || rhs.get(end) != Some(&"{")
            || next(rhs, end) != rhs.len()
        {
            return None;
        }
        let mut rest = &rhs[end + 1..rhs.len() - 1];
        let mut overrides: Vec<String> = vec![];
        while !rest.is_empty() {
            let (key, n) = path(rest, None)?;
            let full = format!("{new}.{key}");
            let value = rest[n..].strip_prefix(&["="])?;
            let stop = find_top(value, ";").unwrap_or(value.len());
            if stop == 0
                || find_top(&value[..stop], "=").is_some()
                || !fields.keys().any(|k| in_tree(k, &full))
                || overrides
                    .iter()
                    .any(|k| in_tree(k, &full) || in_tree(&full, k))
            {
                return None;
            }
            overrides.push(full);
            rest = value.get(stop + 1..).unwrap_or_default();
        }
        if overrides.is_empty() {
            return None;
        }
        for key in fields.keys() {
            if in_tree(key, &new) && !overrides.iter().any(|p| in_tree(key, p)) {
                self.reads.insert(key.clone(), Evidence::Preserved);
            }
        }
        Some(())
    }

    fn inspect(&mut self, w: Words, env: &Env, fields: &Fields) -> Option<()> {
        // Unsupported binders, disjunctions and implications must not
        // manufacture unconditional evidence.
        let opaque = w.iter().any(|t| {
            matches!(
                *t,
                "λ" | ":"
                    | "let"
                    | "where"
                    | "record"
                    | "match"
                    | "¬"
                    | "="
                    | "if"
                    | "case"
                    | "Σ"
                    | "∀"
                    | "∃"
            )
        });
        if opaque {
            for t in w {
                if let Some(&actual) = env.get(t) {
                    self.reads
                        .entry(actual.to_owned())
                        .or_insert(Evidence::Unknown);
                }
            }
            if w.contains(&"record") {
                self.copied(w, env, fields);
            }
            return Some(());
        }
        let read = if w.contains(&"→") || w.contains(&"⊎") {
            Evidence::Unknown
        } else {
            Evidence::Mentioned
        };
        let mut i = 0;
        while i < w.len() {
            if env.contains_key(w[i]) && (i == 0 || w[i - 1] != ".") {
                let (p, len) = path(&w[i..], Some(env))?;
                self.read(p, read);
                i += len;
            } else {
                i += 1
            }
        }
        Some(())
    }
}
