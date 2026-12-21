//! The subset of AnTT that can expose a record's projections without evaluation.
use super::{ident, Definition, Import, Imports, Module, Predicate};
use crate::{bazel::Dependencies, find_top, lexer, next, outer, Words};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn package(root: &str) -> Option<&str> {
    root.strip_suffix("src/lib.rt")
        .or_else(|| root.strip_suffix("src/main.rt"))
        .filter(|dir| dir.is_empty() || dir.ends_with('/'))
}

// Import by the caller's literal build edges. Matching a module name in
// another workspace, or guessing by predicate name, would be unsound.
pub(super) fn import<'a>(w: &[&'a str], root: &str, deps: &Dependencies, into: &mut Imports<'a>) {
    let w = w.strip_prefix(&["pub"]).unwrap_or(w);
    let resolve = |module: &[&str]| {
        if let ["RattleLemmas", ".", part @ ("Options" | "Results")] = module {
            return Some(format!("{}{part}.antt", deps.lemmas.get(root)?));
        }
        let ["Rattle", ".", name, ".", "specs", tail @ ..] = module else {
            return None;
        };
        let own = deps.names.get(root).is_some_and(|n| n == name);
        let external = deps.edges.get(root).and_then(|d| d.get(*name));
        let entry = match (own, external) {
            (true, None) => root,
            (false, Some(other)) => other,
            _ => return None,
        };
        let mut path = format!("{}specs/", package(entry)?);
        if tail.is_empty() {
            path.push_str("Lib");
        }
        for pair in tail.chunks(2) {
            let [".", part] = pair else { return None };
            if !ident(part) {
                return None;
            }
            if !path.ends_with('/') {
                path.push('/');
            }
            path.push_str(part);
        }
        Some(format!("{path}.antt"))
    };
    if let ["use", target @ ..] = w {
        let (module, alias) = match target {
            [module @ .., "as", alias] => (module, *alias),
            [.., last] => (target, *last),
            [] => return,
        };
        into.entry(alias)
            .and_modify(|x| *x = None)
            .or_insert_with(|| resolve(module).map(Import::Module));
        return;
    }
    let ["from", rest @ ..] = w else { return };
    let Some(pos) = rest.iter().position(|s| *s == "use") else {
        return;
    };
    let path = resolve(&rest[..pos]);
    for part in rest[pos + 1..].split(|s| *s == ",") {
        let (name, alias) = match part {
            [n] => (*n, *n),
            [n, "as", a] => (*n, *a),
            [.., "as", a] => ("", *a),
            _ => continue,
        };
        let link = path
            .as_ref()
            .filter(|_| ident(name))
            .map(|p| Import::Member(p.clone(), name));
        into.entry(alias).and_modify(|x| *x = None).or_insert(link);
    }
}

struct Row<'a> {
    line: usize,
    indent: usize,
    words: Vec<&'a str>,
}

// An equation continues on indented lines. A record's indented entries
// are instead separate claims, each with its own continuation lines.
fn rows(src: &str) -> Option<Vec<Row<'_>>> {
    let tokens = lexer::spec(src).ok()?;
    let indents: Vec<_> = src
        .lines()
        .map(|s| s.len() - s.trim_start().len())
        .collect();
    let mut rows: Vec<Row> = Vec::new();
    for (word, line) in tokens.words.into_iter().zip(tokens.lines) {
        if rows.last().is_none_or(|r| r.line != line) {
            rows.push(Row {
                line,
                indent: *indents.get(line - 1)?,
                words: vec![],
            });
        }
        rows.last_mut()?.words.push(word);
    }
    Some(rows)
}

fn joined<'a>(rows: &[Row<'a>]) -> Vec<&'a str> {
    rows.iter().flat_map(|r| r.words.iter().copied()).collect()
}

fn balanced(w: Words) -> bool {
    let mut depth = 0i32;
    for token in w {
        match *token {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => depth -= 1,
            _ => (),
        }
        if depth < 0 {
            return false;
        }
    }
    !w.is_empty() && depth == 0
}

fn binders<'a>(mut w: &[&'a str]) -> Option<Vec<&'a str>> {
    let mut vars = Vec::new();
    while !w.is_empty() {
        if w[0] != "(" || !balanced(w) {
            return None;
        }
        let end = next(w, 0);
        let group = w.get(1..end.checked_sub(1)?)?;
        let colon = group.iter().position(|t| *t == ":")?;
        if colon == 0 || group.len() <= colon + 1 {
            return None;
        }
        vars.extend_from_slice(&group[..colon]);
        w = &w[end..];
    }
    Some(vars)
}

fn arity(mut ty: Words) -> Option<usize> {
    let mut n = 0;
    while let Some(at) = find_top(ty, "→") {
        if at == 0 {
            return None;
        }
        n += binders(&ty[..at]).map_or(1, |b| b.len());
        ty = &ty[at + 1..];
    }
    matches!(ty, ["Type", _]).then_some(n)
}

// Only slots that syntactically end in Type can hold a predicate or
// a proposition. Parenthesized arrows in ordinary value types do not
// turn an arbitrary function argument into a postcondition.
fn binder_slots(mut w: Words) -> Option<Vec<Option<usize>>> {
    let mut slots = Vec::new();
    while !w.is_empty() {
        if w[0] != "(" {
            return None;
        }
        let n = next(w, 0);
        let group = w.get(1..n.checked_sub(1)?)?;
        let at = find_top(group, ":")?;
        let signature = arity(outer(&group[at + 1..]));
        slots.extend(vec![signature; at]);
        w = &w[n..];
    }
    Some(slots)
}

fn predicate_slots(mut w: Words) -> Vec<Option<usize>> {
    let mut slots = Vec::new();
    while let Some(at) = find_top(w, "→") {
        let arg = &w[..at];
        if let Some(list) = binder_slots(arg) {
            slots.extend(list)
        } else {
            slots.push(arity(outer(arg)))
        }
        w = &w[at + 1..];
    }
    slots
}

fn record<'a>(
    header: &[&'a str],
    mut fields: &[Row<'a>],
) -> Option<(Vec<&'a str>, Vec<Vec<&'a str>>)> {
    let [args @ .., ":", "Type", _, "where"] = header else {
        return None;
    };
    let params = binders(args)?;
    let mut terms = Vec::new();
    let indent = fields.first()?.indent;
    while let Some(row) = fields.first() {
        if row.indent != indent {
            return None;
        }
        let n = 1 + fields[1..].iter().take_while(|r| r.indent > indent).count();
        let field = joined(&fields[..n]);
        let at = field.iter().position(|s| *s == ":")?;
        if at < 2
            || field[0] != "pub"
            || field[1..at].iter().enumerate().any(|(i, s)| {
                if i % 2 == 0 {
                    !ident(s) || params.contains(s)
                } else {
                    *s != "-"
                }
            })
        {
            return None;
        }
        terms.push(field[at + 1..].to_vec());
        fields = &fields[n..];
    }
    Some((params, terms))
}

// An anonymous module exports names into the containing file. Within
// it, each declaration sees the prefix of arguments bound by its lexical
// ancestors. A same-spelled binder in a sibling block is unrelated.
#[derive(Clone, Default)]
struct Context<'a> {
    captures: Vec<(usize, &'a str)>,
    hidden: BTreeSet<&'a str>,
    slots: Vec<Option<usize>>,
    header: Vec<&'a str>,
    depth: usize,
}

impl<'a> Context<'a> {
    fn enter(&self, row: &Row<'a>) -> Option<Self> {
        let ["mod", "_", mut_args @ .., "where"] = row.words.as_slice() else {
            return None;
        };
        if self.depth >= 12 || mut_args.is_empty() || !balanced(mut_args) {
            return None;
        }
        let mut ctx = self.clone();
        ctx.depth += 1;
        ctx.header.extend(&row.words);
        let mut args = mut_args;
        let mut names: BTreeSet<_> = ctx
            .captures
            .iter()
            .map(|(_, name)| *name)
            .chain(ctx.hidden.iter().copied())
            .collect();
        while !args.is_empty() {
            if !matches!(args[0], "(" | "{") {
                return None;
            }
            let end = next(args, 0);
            let vars = &args[1..end - 1];
            if let ["{", level, "}"] = &args[..end] {
                if !ident(level) || !names.insert(level) {
                    return None;
                }
                ctx.hidden.insert(*level);
                args = &args[end..];
                continue;
            }
            let colon = vars.iter().position(|s| *s == ":")?;
            if colon == 0 || vars.len() <= colon + 1 {
                return None;
            }
            for &name in &vars[..colon] {
                if !ident(name) || !names.insert(name) || names.len() > 32 {
                    return None;
                }
                if args[0] == "(" {
                    ctx.slots.push(arity(outer(&vars[colon + 1..])));
                    ctx.captures.push((row.line, name))
                } else {
                    ctx.hidden.insert(name);
                }
            }
            args = &args[end..];
        }
        Some(ctx)
    }
}

// Recognize exhaustive two-arm dispatch by its equations, never by
// the wrapper's short name. Each arm must apply its selected parameter
// exactly once to its own payload, or return the nullary fact directly.
pub(super) struct Arm<'a> {
    pub tag: &'a str,
    pub index: usize,
    pub payload: bool,
}

fn arm<'a>(name: &str, eq: &[&'a str]) -> Option<Arm<'a>> {
    if eq.first() != Some(&name) {
        return None;
    }
    let (tag, a, b, chosen, payload) = match &eq[1..] {
        ["(", tag, value, ")", a, b, "=", chosen, arg]
            if value == arg && ident(value) && value != chosen =>
        {
            (*tag, *a, *b, *chosen, true)
        }
        ["none", a, b, "=", chosen] => ("none", *a, *b, *chosen, false),
        _ => return None,
    };
    if !ident(chosen) {
        return None;
    }
    let index = match (a, b) {
        ("_", x) if x == chosen => 2,
        (x, "_") if x == chosen => 1,
        _ => return None,
    };
    Some(Arm {
        tag,
        index,
        payload,
    })
}

fn dispatch<'a>(
    name: &str,
    slots: &[Option<usize>],
    a: &[&'a str],
    b: &[&'a str],
) -> Option<[Arm<'a>; 2]> {
    let arms = [arm(name, a)?, arm(name, b)?];
    if slots.len() != 3
        || slots[0].is_some()
        || arms[0].index == arms[1].index
        || !matches!(
            (arms[0].tag, arms[1].tag),
            ("Ok", "Err") | ("Err", "Ok") | ("some", "none") | ("none", "some")
        )
        || arms
            .iter()
            .any(|a| slots[a.index] != Some(usize::from(a.payload)))
    {
        return None;
    }
    Some(arms)
}

pub(super) fn parse<'a>(
    path: &str,
    src: &'a str,
    root: &str,
    deps: &Dependencies,
) -> Option<Module<'a>> {
    let rows = rows(src)?;
    let mut module = Module::default();
    let mut seen = BTreeSet::new();
    collect(
        &rows,
        &Context::default(),
        &mut module,
        &mut seen,
        path,
        root,
        deps,
    );
    Some(module)
}

fn collect<'a>(
    rows: &[Row<'a>],
    ctx: &Context<'a>,
    module: &mut Module<'a>,
    seen: &mut BTreeSet<&'a str>,
    path: &str,
    root: &str,
    deps: &Dependencies,
) {
    let Some(indent) = rows.iter().map(|r| r.indent).min() else {
        return;
    };
    if ctx.depth == 0 && indent != 0 {
        return;
    }
    if ctx.depth > 0
        && rows.iter().any(|r| {
            r.indent == indent
                && matches!(
                    r.words.as_slice(),
                    ["use" | "from", ..] | ["pub", "use" | "from", ..]
                )
        })
    {
        return;
    }
    let mut declarations = BTreeMap::<_, usize>::new();
    let mut top = vec![];
    for (i, r) in rows.iter().enumerate().filter(|(_, r)| r.indent == indent) {
        top.push(i);
        let words = r.words.strip_prefix(&["abbrev"]).unwrap_or(&r.words);
        let words = words.strip_prefix(&["pub"]).unwrap_or(words);
        let name = match words {
            ["record" | "data", name, ..] | [name, ..] => *name,
            _ => continue,
        };
        *declarations.entry(name).or_default() += 1;
    }
    for &name in declarations.keys() {
        if !seen.insert(name) {
            module.defs.remove(name);
            module.ambiguous.insert(name);
        }
        if !ctx.captures.is_empty() {
            module.implicit.insert(name);
        }
    }
    top.push(rows.len());
    for (i, range) in top.windows(2).enumerate() {
        let block = &rows[range[0]..range[1]];
        let first = &block[0];
        let words = first
            .words
            .strip_prefix(&["abbrev"])
            .unwrap_or(&first.words);
        if words.starts_with(&["mod", "_"]) {
            if let Some(child) = ctx.enter(first) {
                collect(&block[1..], &child, module, seen, path, root, deps);
            }
            continue;
        }
        if let ["pub", "mod", child] = words {
            if ctx.depth == 0 {
                module.children.insert(*child);
            }
            continue;
        }
        if matches!(words, ["from" | "use", ..] | ["pub", "from" | "use", ..]) {
            let statement = joined(block);
            if words.starts_with(&["pub", "from"]) {
                let mut public = Imports::new();
                import(&statement, root, deps, &mut public);
                module.exports.extend(public.into_keys());
            }
            import(&statement, root, deps, &mut module.imports);
            continue;
        }
        let mut slots = ctx.slots.clone();
        let mut arms = None;
        let (name, params, terms, source, accessor, forward) = match words {
            ["pub", "record", name, rest @ ..] if declarations.get(name) == Some(&1) => {
                let Some(start) = block.iter().position(|r| r.words.last() == Some(&"where"))
                else {
                    continue;
                };
                let mut header = rest.to_vec();
                header.extend(joined(&block[1..=start]));
                let Some((params, terms)) = record(&header, &block[start + 1..]) else {
                    continue;
                };
                slots.extend(binder_slots(&header[..header.len() - 4]).unwrap_or_default());
                (*name, params, terms, joined(block), false, 0)
            }
            ["pub", name, ":", ..]
                if declarations.get(name) == Some(&3) && ctx.captures.is_empty() =>
            {
                let Some(&end) = top.get(i + 3) else { continue };
                let header = joined(block);
                let ty = &header[header.iter().position(|t| *t == ":").unwrap() + 1..];
                if !balanced(&header) || arity(ty) != Some(3) {
                    continue;
                }
                slots = predicate_slots(ty);
                arms = dispatch(
                    name,
                    &slots,
                    &joined(&rows[range[1]..top[i + 2]]),
                    &joined(&rows[top[i + 2]..end]),
                );
                if arms.is_none() {
                    continue;
                }
                (
                    *name,
                    vec![],
                    vec![],
                    joined(&rows[range[0]..end]),
                    false,
                    3,
                )
            }
            ["pub", name, ":", ..] if declarations.get(name) == Some(&2) => {
                let Some(&end) = top.get(i + 2) else { continue };
                let header = joined(block);
                let eq = joined(&rows[range[1]..end]);
                if !balanced(&header) || eq.first() != Some(name) {
                    continue;
                }
                let Some(at) = eq.iter().position(|s| *s == "=") else {
                    continue;
                };
                let Some(vars) = eq.get(1..at) else { continue };
                let sig = header.iter().position(|s| *s == ":").unwrap();
                let ty = &header[sig + 1..];
                // A plain selector is useful on the two sides of an equality.
                // Never treat a value-producing helper as a predicate.
                let accessor = ty.iter().filter(|t| **t == "→").count() == 1
                    && !ty.contains(&"Type")
                    && ty.iter().all(|t| ident(t) || *t == "→")
                    && vars.len() == 1
                    && eq.get(at + 1) == vars.first()
                    && eq.get(at + 2) == Some(&".")
                    && super::path(&eq[at + 1..], None)
                        .is_some_and(|(_, n)| n == eq.len() - at - 1);
                let forward = if accessor {
                    if !ctx.captures.is_empty() {
                        continue;
                    }
                    0
                } else {
                    let Some(n) = arity(ty).and_then(|n| n.checked_sub(vars.len())) else {
                        continue;
                    };
                    slots.extend(predicate_slots(ty));
                    // Only a named application may forward trailing arguments.
                    if n > 0 && !eq.get(at + 1).is_some_and(|s| ident(s)) {
                        continue;
                    }
                    n
                };
                (
                    *name,
                    vars.to_vec(),
                    vec![eq[at + 1..].to_vec()],
                    joined(&rows[range[0]..end]),
                    accessor,
                    forward,
                )
            }
            _ => continue,
        };
        let mut unique = ctx.hidden.clone();
        let params: Vec<_> = ctx.captures.iter().map(|(_, v)| *v).chain(params).collect();
        if !ident(name)
            || module.ambiguous.contains(name)
            || params.len() + forward == 0
            || params.len() + forward > 32
            || !params.iter().all(|p| ident(p) && unique.insert(*p))
            || !terms
                .iter()
                .all(|t| balanced(t) && find_top(t, "=").is_none())
        {
            continue;
        }
        let origin = Predicate {
            path: path.to_owned(),
            name: name.to_owned(),
            line: first.line,
            definition: [ctx.header.as_slice(), &source].concat().join(" ").into(),
        };
        module.defs.insert(
            name,
            Definition {
                params,
                terms,
                origin,
                captures: ctx.captures.clone(),
                slots,
                arms,
                accessor,
                forward,
            },
        );
    }
}
