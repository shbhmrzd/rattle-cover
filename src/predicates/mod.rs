//! Trace explicit post-state projections through local AnTT predicates.
//! A whole record passed to an opaque call stays unknown on that subtree.
mod callback;
mod guard;
mod parse;
mod patterns;
mod records;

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

const MAX_DEPTH: usize = 16;
const MAX_CALLS: usize = 128;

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
    builder: bool,
    captures: Vec<(usize, &'a str)>,
    forward: usize,
    slots: Vec<Option<usize>>,
    arms: Option<patterns::Cases<'a>>,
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
    implicit: BTreeSet<&'a str>,
    ambiguous: BTreeSet<&'a str>,
    exports: BTreeSet<&'a str>,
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
        for dir in index.dependencies.lemmas.values().collect::<BTreeSet<_>>() {
            for part in ["Lib", "Options", "Results"] {
                let path = format!("{dir}{part}.antt");
                if let Some(m) = sources
                    .get(&path)
                    .and_then(|src| parse::parse(&path, src, "", &index.dependencies))
                {
                    catalog.specs.insert(path, m);
                }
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
        self.exported(path, name, 0)
    }

    // Every hop must be an unambiguous public member in the declared
    // module tree. Cycles and private imports cannot grant visibility.
    fn exported(&self, path: &str, name: &str, depth: usize) -> Option<&Definition<'a>> {
        if depth >= 12 {
            return None;
        }
        let (dir, tail) = path
            .rsplit_once("lemmas/src/")
            .map(|(p, t)| (format!("{p}lemmas/src/"), t))
            .or_else(|| {
                path.rsplit_once("specs/")
                    .map(|(p, t)| (format!("{p}specs/"), t))
            })?;
        let mut parent = format!("{dir}Lib.antt");
        if tail != "Lib.antt" {
            for part in tail.strip_suffix(".antt")?.split('/') {
                if !self.specs.get(&parent)?.children.contains(part) {
                    return None;
                }
                parent = child(&parent, part);
            }
        }
        let m = self.specs.get(path)?;
        if let Some(link) = m.imports.get(name) {
            if !m.exports.contains(name) || m.defs.contains_key(name) || m.ambiguous.contains(name)
            {
                return None;
            }
            let Import::Member(target, decl) = link.as_ref()? else {
                return None;
            };
            return self.exported(target, decl, depth + 1);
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

    pub fn refine(&self, file: &str, params: Words, clauses: &[(usize, Words)], f: &mut Function) {
        if !self.scopes.contains_key(file) {
            return;
        }
        if !f.specs.is_empty()
            || !f
                .branches
                .iter()
                .any(|b| b.fields.values().any(|v| *v == Evidence::Unknown))
        {
            return;
        }
        let selectors: BTreeSet<_> = f
            .branches
            .iter()
            .filter_map(|b| b.condition.split_once(" ≡ ").map(|(p, _)| p.to_owned()))
            .collect();
        if selectors.len() > 1 {
            return;
        }
        let inputs: Env = crate::shapes::parts(params)
            .filter_map(crate::spec::parameter)
            .chain(["result"])
            .map(|n| (n, n))
            .collect();
        let mut used = BTreeMap::new();
        for (ordinal, branch) in f.branches.iter_mut().enumerate() {
            let Some(expansion) = self.branch(file, &inputs, clauses, selectors.first(), branch)
            else {
                continue;
            };
            let mut changed = false;
            for (key, v) in &mut branch.fields {
                if *v != Evidence::Unknown {
                    continue;
                }
                let Some(&value) = expansion.reads.get(key) else {
                    continue;
                };
                if value == Evidence::Unknown {
                    continue;
                }
                *v = value;
                if value == Evidence::Unmentioned {
                    f.hints
                        .omissions
                        .entry(ordinal)
                        .or_default()
                        .insert(key.clone(), crate::omissions::context(key));
                }
                if value == Evidence::Conditional {
                    branch
                        .conditions
                        .insert(key.clone(), expansion.conditions[key].clone());
                }
                *f.resolved_unknowns.entry(v.label().to_owned()).or_default() += 1;
                changed = true;
            }
            if changed {
                used.extend(expansion.used);
            }
        }
        f.predicates = used.into_values().collect();
    }

    fn branch(
        &self,
        file: &str,
        inputs: &Env,
        clauses: &[(usize, Words)],
        selector: Option<&String>,
        branch: &crate::Branch,
    ) -> Option<Expansion> {
        let caller = Frame {
            direct: true,
            def: None,
            file,
            env: inputs.clone(),
            forwarded: &[],
        };
        let mut expansion = Expansion::default();
        let mut untouched = vec![];
        let mut roots = BTreeSet::new();
        for &(_, clause) in clauses {
            let mut clause = outer(clause);
            if let Some(at) = find_top(clause, "→") {
                let test = outer(&clause[..at]);
                if let [left @ .., "≡", v] = test {
                    let key = outer(left).join("");
                    if selector == Some(&key)
                        && (matches!(*v, "true" | "false") || v.bytes().all(|c| c.is_ascii_digit()))
                    {
                        if branch.condition != format!("{key} ≡ {v}") {
                            continue;
                        }
                        clause = outer(&clause[at + 1..]);
                    }
                }
            }
            for term in conjuncts(clause) {
                let mut body = term;
                if let Some(test) = guard::implication(term, inputs) {
                    untouched.extend(test.premises);
                    expansion.under.push(test.display);
                    body = test.conclusion;
                }
                for term in conjuncts(body) {
                    // Stage each conjunct independently. An exhausted or
                    // cyclic call must yield no partial evidence and must
                    // not erase the evidence of another conjunct.
                    let mut local = Expansion {
                        under: expansion.under.clone(),
                        calls: expansion.calls,
                        ..Expansion::default()
                    };
                    let Some((def, args)) = self.resolve(&caller, term).and_then(|(d, w)| {
                        Some((d, self.bind(&caller, d, w, &mut local, &branch.fields)?))
                    }) else {
                        untouched.push(term);
                        continue;
                    };
                    let candidates: Vec<_> = args
                        .iter()
                        .filter(|path| {
                            let mut parts = path.split('.');
                            let output =
                                parts.next() == Some("result") || parts.next() == Some("new");
                            output
                                && !branch.fields.contains_key(*path)
                                && branch
                                    .fields
                                    .iter()
                                    .any(|(k, v)| *v == Evidence::Unknown && in_tree(k, path))
                        })
                        .collect();
                    let captures = args.iter().any(|a| {
                        a.starts_with("#fn:")
                            || a.starts_with("#case:")
                            || a.starts_with("#record:")
                    });
                    if !def.predicate()
                        || (candidates.is_empty() && !captures)
                        || args.len() != def.arity()
                    {
                        untouched.push(term);
                        continue;
                    }
                    // An argument we cannot substitute must not cause
                    // omissions, even if another argument can be resolved.
                    if args.iter().any(|a| a == "#opaque") {
                        untouched.push(term);
                    }
                    let mut captured = BTreeSet::new();
                    if captures {
                        local.protect_captures(&branch.fields, &mut captured, &args);
                        if captured.is_empty() && candidates.is_empty() {
                            untouched.push(term);
                            continue;
                        }
                    }
                    let success = self.expand(def, &args, &mut local, &branch.fields, 0);
                    expansion.calls = local.calls;
                    if success.is_none() {
                        untouched.push(term);
                        continue;
                    }
                    expansion.merge(local);
                    roots.extend(captured);
                    roots.extend(candidates.into_iter().cloned());
                }
                expansion.under.clear();
            }
        }
        if roots.is_empty() {
            return None;
        }
        let mut refined: Fields = branch
            .fields
            .keys()
            .map(|k| (k.clone(), Evidence::Unmentioned))
            .collect();
        for term in untouched {
            references(&mut refined, term, Evidence::Unknown);
            // Do not interpret a higher-order call's semantics. For a single
            // fresh lambda binder, restrict its impact to the paths passed
            // into the body. The dot after the binder is not a projection.
            if let Some(at) = term.iter().position(|t| *t == "λ") {
                if let [name, ".", tail @ ..] = &term[at + 1..] {
                    if (ident(name) || *name == "_")
                        && !inputs.contains_key(name)
                        && !tail.contains(&"λ")
                    {
                        references(&mut refined, tail, Evidence::Unknown);
                        continue;
                    }
                }
                for root in &roots {
                    if term.contains(&root.split('.').next().unwrap()) {
                        mark_tree(&mut refined, root, Evidence::Unknown);
                    }
                }
            }
        }
        let mut observed = BTreeSet::new();
        let mut conditions = crate::implication::Conditions::new();
        for (path, value) in expansion.reads {
            if refined.keys().any(|key| in_tree(key, &path)) {
                let leaf = refined.contains_key(&path);
                // Only a guarded equality on a whole record distributes
                // to its leaves. An opaque call under another guard cannot
                // supply an alternative condition for those leaves.
                let guards = if leaf {
                    expansion.conditions.get(&path)
                } else {
                    expansion.copies.get(&path)
                };
                let label = match value {
                    Evidence::Mentioned | Evidence::Conditional if !leaf => {
                        if guards.is_some() {
                            Evidence::Conditional
                        } else {
                            Evidence::Unknown
                        }
                    }
                    _ => value,
                };
                mark_tree(&mut refined, &path, label);
                if label == Evidence::Conditional {
                    let guards = guards?;
                    for key in refined.keys().filter(|k| in_tree(k, &path)) {
                        conditions
                            .entry(key.clone())
                            .or_default()
                            .extend(guards.iter().cloned());
                    }
                }
                if value > Evidence::Conditional {
                    observed.extend(roots.iter().filter(|r| in_tree(&path, r)).cloned());
                }
            } else if let Some((_, v)) = refined.iter_mut().find(|(k, _)| in_tree(&path, k)) {
                *v = (*v).max(Evidence::Unknown);
            } else if let Some(root) = roots.iter().find(|r| in_tree(&path, r)) {
                mark_tree(&mut refined, root, Evidence::Unknown);
            }
        }
        refined.retain(|key, value| {
            roots.iter().any(|r| in_tree(key, r))
                && (*value != Evidence::Unmentioned || observed.iter().any(|r| in_tree(key, r)))
        });
        expansion.conditions = conditions;
        expansion.reads = refined;
        Some(expansion)
    }

    // A call written inside an anonymous module already has the
    // arguments from its common lexical prefix. Other modules, including
    // sibling blocks with identical parameter names, require explicit args.
    fn expand(
        &self,
        def: &Definition,
        args: &[String],
        out: &mut Expansion,
        fields: &Fields,
        depth: usize,
    ) -> Option<()> {
        if depth >= MAX_DEPTH || out.calls >= MAX_CALLS || args.len() != def.arity() {
            return None;
        }
        for (index, value) in args.iter().enumerate() {
            if let Some(f) = out.callback(value) {
                if def.slots.get(index) != Some(&Some(f.arity())) {
                    return None;
                }
            }
        }
        out.calls += 1;
        out.note(&def.origin);
        let env: Env = def
            .params
            .iter()
            .copied()
            .zip(args.iter().map(String::as_str))
            .collect();
        let frame = Frame {
            direct: false,
            def: Some(def),
            file: &def.origin.path,
            env,
            forwarded: &args[def.params.len()..],
        };
        if let Some(cases) = &def.arms {
            return self.match_cases(cases, &frame, frame.forwarded, out, fields, depth);
        }
        for expr in &def.terms {
            if def.forward > 0 {
                self.term(&frame, outer(expr), out, fields, depth)?;
            } else {
                for term in conjuncts(expr) {
                    self.term(&frame, term, out, fields, depth)?;
                }
            }
        }
        Some(())
    }

    fn term(
        &self,
        frame: &Frame,
        term: Words,
        out: &mut Expansion,
        fields: &Fields,
        depth: usize,
    ) -> Option<()> {
        let env = &frame.env;
        term.first()?;
        if depth >= MAX_DEPTH {
            return None;
        }
        if frame.forwarded.is_empty() && term.first() == Some(&"elim") {
            return self.eliminate(frame, term, out, fields, depth);
        }
        if frame.forwarded.is_empty() && term.contains(&"→") {
            let display: Env = env.iter().map(|(&k, &p)| (k, out.display(p))).collect();
            if let Some(test) = guard::implication(term, &display) {
                for premise in test.premises {
                    // A test of a field is not evidence for the conclusion.
                    self.protect_implicit(frame, premise, out);
                    out.protect_paths(premise, env)?;
                }
                out.under.push(test.display);
                for nested in conjuncts(test.conclusion) {
                    self.term(frame, nested, out, fields, depth + 1)?;
                }
                out.under.pop();
                return Some(());
            }
        }
        if let Some(callback) = env.get(term[0]).and_then(|v| out.callback(v)) {
            if let Some(mut args) = arguments(&term[1..], Some(env), fields) {
                args.extend_from_slice(frame.forwarded);
                if args.len() == callback.arity() {
                    return self.invoke(&callback, &args, out, fields, depth + 1);
                }
            }
            out.protect(term, env);
            for p in frame.forwarded {
                out.read(p.clone(), Evidence::Unknown);
            }
            return Some(());
        }
        if let Some((inner, tail)) = self.resolve(frame, term).filter(|(d, _)| d.predicate()) {
            if let Some(mut actual) = self.bind(frame, inner, tail, out, fields) {
                let common = frame.common(inner);
                let mut full = frame.prefix(inner);
                full.append(&mut actual);
                full.extend_from_slice(frame.forwarded);
                if full.len() == inner.arity() {
                    self.protect_implicit(frame, tail, out);
                    out.protect_captures(fields, &mut BTreeSet::new(), &full);
                    // A projected leaf is visibly read at this call site,
                    // even when its callee uses the value only under a guard.
                    // Passing a record does not read all its descendants.
                    for p in &full[common..full.len() - frame.forwarded.len()] {
                        if fields.contains_key(p) {
                            out.read(p.clone(), Evidence::Mentioned);
                        }
                    }
                    return self.expand(inner, &full, out, fields, depth + 1);
                }
                // Do not guess at a partial application.
                out.protect_paths(term, env)?;
                self.protect_implicit(frame, term, out);
                for p in frame.forwarded {
                    out.read(p.clone(), Evidence::Unknown);
                }
                return Some(());
            }
        }
        self.protect_implicit(frame, term, out);
        if !frame.forwarded.is_empty() {
            // An opaque function still receives every forwarded argument.
            for p in frame.forwarded {
                out.read(p.clone(), Evidence::Unknown);
            }
            if arguments(term, Some(env), fields).is_none() {
                out.protect(term, env);
                return Some(());
            }
        }
        if let Some(at) = find_top(term, "≡") {
            if let (Some((a, sa)), Some((b, sb))) = (
                self.projection(frame, &term[..at]),
                self.projection(frame, &term[at + 1..]),
            ) {
                for origin in [sa, sb].into_iter().flatten() {
                    out.note(origin)
                }
                let (a, b) = (out.project(a), out.project(b));
                for (new, old) in [(&a, &b), (&b, &a)] {
                    let read = if preserved(new, old) {
                        Evidence::Preserved
                    } else {
                        Evidence::Mentioned
                    };
                    out.read(new.to_owned(), read);
                }
                return Some(());
            }
        }
        out.inspect(term, env, fields)
    }

    fn protect_implicit(&self, frame: &Frame, w: Words, out: &mut Expansion) {
        // A bare local name may close over any module parameter, including
        // private helpers and equations we cannot parse.
        let Some(def) = frame.def else { return };
        let m = &self.specs[&def.origin.path];
        if w.iter().any(|t| m.implicit.contains(t)) {
            for (_, name) in &def.captures {
                out.read(frame.env[name].to_owned(), Evidence::Unknown);
            }
        }
    }

    // A complete equality side may project through a named selector,
    // including a suffix such as (tables_of w').edges.
    fn projection(&self, frame: &Frame, expr: Words) -> Option<(String, Option<&Predicate>)> {
        let w = outer(expr);
        let env = &frame.env;
        if let Some((p, n)) = path(w, Some(env)) {
            if n == w.len() {
                return Some((p, None));
            }
        }
        let (call, suffix) = if w.first() == Some(&"(") {
            let end = next(w, 0);
            (outer(&w[..end]), &w[end..])
        } else {
            (w, &w[w.len()..])
        };
        let (selector, rest) = self.resolve(frame, call).filter(|(d, _)| d.accessor)?;
        let arg = outer(rest);
        let (actual, n) = path(arg, Some(env))?;
        if n != arg.len() {
            return None;
        }
        let formal = Env::from([(selector.params[0], actual.as_str())]);
        let (mut field, _) = path(&selector.terms[0], Some(&formal))?;
        for pair in suffix.chunks(2) {
            let [".", name] = pair else { return None };
            if !ident(name) {
                return None;
            }
            field.push('.');
            field.push_str(name);
        }
        Some((field, Some(&selector.origin)))
    }
}

struct Frame<'a> {
    direct: bool,
    def: Option<&'a Definition<'a>>,
    file: &'a str,
    env: Env<'a>,
    forwarded: &'a [String],
}

impl Definition<'_> {
    fn predicate(&self) -> bool {
        !self.accessor && !self.builder
    }
    fn arity(&self) -> usize {
        self.params.len() + self.forward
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
        // The model of a tuple struct projects field-0, field-1, ...
        if *field == "field" {
            if let ["-", index, ..] = &w[end..] {
                if index.bytes().all(|c| c.is_ascii_digit()) {
                    value.push('-');
                    value.push_str(index);
                    end += 2;
                }
            }
        }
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
                if inner.is_empty() {
                    return None;
                }
                if let Some(e) = env {
                    if inner.iter().any(|t| e.contains_key(t)) {
                        return None;
                    }
                    args.push("#".into());
                } else if inner.iter().any(|t| {
                    *t == "result" || fields.keys().any(|k| k.split('.').next() == Some(t))
                }) {
                    if inner.iter().any(|s| {
                        matches!(*s, "λ" | "→" | "⊎" | ":" | "let" | "match" | "record" | "=")
                    }) {
                        return None;
                    }
                    args.push("#opaque".into());
                } else {
                    args.push("#".into());
                }
            }
            w = &w[end..];
            continue;
        }
        if matches!(
            w[0],
            "λ" | "let" | "where" | "match" | "record" | "if" | "case"
        ) {
            return None;
        }
        let (arg, n) = path(w, env)?;
        args.push(arg);
        w = &w[n..];
    }
    Some(args)
}

#[derive(Default)]
struct Expansion {
    records: Vec<records::Record>,
    variants: Vec<(String, Vec<String>)>,
    callbacks: Vec<std::rc::Rc<callback::Closure>>,
    under: Vec<String>,
    copies: crate::implication::Conditions,
    conditions: crate::implication::Conditions,
    calls: usize,
    reads: Fields,
    used: BTreeMap<(String, String), Predicate>,
}

impl Expansion {
    fn merge(&mut self, other: Self) {
        self.used.extend(other.used);
        for (path, value) in other.reads {
            let label = self.reads.entry(path).or_insert(Evidence::Unmentioned);
            *label = (*label).max(value);
        }
        for (path, guards) in other.conditions {
            self.conditions.entry(path).or_default().extend(guards);
        }
        for (path, guards) in other.copies {
            self.copies.entry(path).or_default().extend(guards);
        }
    }

    fn note(&mut self, src: &Predicate) {
        self.used
            .entry((src.path.clone(), src.name.clone()))
            .or_insert_with(|| src.clone());
    }
    // Only use on a validated premise or a simple application with no
    // lexical binders. A test of p.flag cannot hide a sibling omission.
    fn protect_paths(&mut self, w: Words, env: &Env) -> Option<()> {
        for (i, t) in w.iter().enumerate() {
            if env.contains_key(t) && (i == 0 || w[i - 1] != ".") {
                let (p, _) = path(&w[i..], Some(env))?;
                self.read(p, Evidence::Unknown);
            }
        }
        Some(())
    }

    fn protect(&mut self, w: Words, env: &Env) {
        for t in w {
            if let Some(&actual) = env.get(t) {
                self.read(actual.to_owned(), Evidence::Unknown);
            }
        }
    }

    fn read(&mut self, path: String, mut evidence: Evidence) {
        let path = self.project(path);
        if !self.under.is_empty() && evidence > Evidence::Unknown {
            if evidence == Evidence::Preserved {
                self.copies
                    .entry(path.clone())
                    .or_default()
                    .insert(self.under.join(" → "));
            }
            self.conditions
                .entry(path.clone())
                .or_default()
                .insert(self.under.join(" → "));
            evidence = Evidence::Conditional;
        }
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
        let (new, old) = (self.project(new), self.project(old));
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
                self.read(key.clone(), Evidence::Preserved);
            }
        }
        Some(())
    }

    fn inspect(&mut self, w: Words, env: &Env, fields: &Fields) -> Option<()> {
        // Unsupported binders, disjunctions and implications must not
        // manufacture unconditional evidence.
        // The left side of an equality is still a reference even when
        // the right side selects among several alternatives.
        if let Some(at) = find_top(w, "≡") {
            if w.get(at + 1) == Some(&"elim") {
                if let Some((p, n)) = path(&w[..at], Some(env)) {
                    if n == at {
                        self.read(p, Evidence::Mentioned);
                        self.protect(&w[at + 1..], env);
                        return Some(());
                    }
                }
            }
        }
        let opaque = w.iter().any(|t| {
            matches!(
                *t,
                "λ" | ":"
                    | "let"
                    | "where"
                    | "record"
                    | "match"
                    | "elim"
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
            self.protect(w, env);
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
