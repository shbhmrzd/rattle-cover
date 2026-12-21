//! A small interpreter for predicate arguments. A closure retains its
//! lexical module and argument bindings. A call never evaluates Rattle.
use super::{arguments, conjuncts, ident, path, Catalog, Definition, Env, Expansion, Frame};
use crate::{evidence::in_tree, find_top, next, outer, Evidence, Fields, Words};
use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

pub(super) enum Closure {
    Named {
        file: String,
        name: String,
        given: Vec<String>,
        remaining: usize,
    },
    Lambda {
        file: String,
        owner: Option<String>,
        params: Vec<String>,
        body: Vec<String>,
        env: BTreeMap<String, String>,
    },
}

impl Closure {
    pub(super) fn arity(&self) -> usize {
        match self {
            Self::Named { remaining, .. } => *remaining,
            Self::Lambda { params, .. } => params.len(),
        }
    }
}

impl Frame<'_> {
    pub(super) fn common(&self, callee: &Definition) -> usize {
        let Some(owner) = self.def.filter(|d| d.origin.path == callee.origin.path) else {
            return 0;
        };
        owner
            .captures
            .iter()
            .zip(&callee.captures)
            .take_while(|(a, b)| a == b)
            .count()
    }
    pub(super) fn prefix(&self, callee: &Definition) -> Vec<String> {
        callee.params[..self.common(callee)]
            .iter()
            .map(|k| self.env[k].to_owned())
            .collect()
    }
}

impl Expansion {
    // These internal handles cannot be written as projection roots. They
    // remain local to one outcome and never appear in guards or reports.
    pub(super) fn callback(&self, value: &str) -> Option<Rc<Closure>> {
        let idx = value.strip_prefix("#fn:")?.parse::<usize>().ok()?;
        self.callbacks.get(idx).cloned()
    }

    fn save(&mut self, closure: Closure) -> Option<String> {
        if self.callbacks.len() >= super::MAX_CALLS {
            return None;
        }
        let handle = format!("#fn:{}", self.callbacks.len());
        self.callbacks.push(Rc::new(closure));
        Some(handle)
    }

    // An output captured by a callback is never evidence of an omission.
    // We only refine it where the applied body supplies a positive read.
    pub(super) fn protect_captures(
        &mut self,
        fields: &Fields,
        roots: &mut BTreeSet<String>,
        args: &[String],
    ) {
        for arg in args {
            self.protect_inputs(arg, fields, roots);
            let Some(closure) = self.callback(arg) else {
                continue;
            };
            match closure.as_ref() {
                Closure::Lambda { env, body, .. } => {
                    let words: Vec<_> = body.iter().map(String::as_str).collect();
                    let env: Env = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
                    for (i, t) in words.iter().enumerate() {
                        // The dot before a captured path can also terminate a
                        // nested lambda binder. Prefer over-protecting a path.
                        if env.contains_key(t) {
                            if let Some((actual, _)) = path(&words[i..], Some(&env)) {
                                self.capture(actual, fields, roots)
                            }
                        }
                    }
                }
                Closure::Named { given, .. } => {
                    for p in given {
                        self.capture(p.clone(), fields, roots);
                    }
                }
            }
        }
    }
    fn protect_inputs(&mut self, key: &str, fields: &Fields, roots: &mut BTreeSet<String>) {
        // Constructors only accept simple paths, never other handles.
        let inputs = self
            .inputs(key)
            .map(<[_]>::to_vec)
            .or_else(|| self.variant(key).map(|(_, values)| values));
        if let Some(inputs) = inputs {
            for actual in inputs {
                self.capture_path(actual, fields, roots);
            }
        }
    }

    fn capture(&mut self, actual: String, fields: &Fields, roots: &mut BTreeSet<String>) {
        self.protect_inputs(&actual, fields, roots);
        self.capture_path(self.project(actual), fields, roots);
    }

    fn capture_path(&mut self, actual: String, fields: &Fields, roots: &mut BTreeSet<String>) {
        if fields
            .iter()
            .any(|(k, v)| *v == Evidence::Unknown && in_tree(k, &actual))
        {
            self.read(actual.clone(), Evidence::Unknown);
            roots.insert(actual);
        }
    }
}

// Parenthesized terms form one slot. An unparenthesized lambda consumes
// the rest of the application, including conjunctions in its body.
fn split(mut w: Words<'_>) -> Option<Vec<Words<'_>>> {
    let mut out = Vec::new();
    while !w.is_empty() {
        let n = match w[0] {
            "λ" => w.len(),
            "(" => next(w, 0),
            _ => path(w, None)?.1,
        };
        out.push(&w[..n]);
        w = &w[n..];
        if out.len() > 32 {
            return None;
        }
    }
    Some(out)
}

fn lambda<'a>(expr: Words<'a>, arity: usize, env: &Env) -> Option<(Vec<String>, Words<'a>)> {
    let mut w = outer(expr);
    let mut params = Vec::new();
    while let ["λ", rest @ ..] = w {
        let dot = find_top(rest, ".")?;
        if dot == 0 {
            return None;
        }
        let mut args = &rest[..dot];
        while !args.is_empty() {
            let n = next(args, 0);
            let name = match &args[..n] {
                [name] => *name,
                ["(", name, ":", ty @ .., ")"] if !ty.is_empty() && !ty.contains(&"λ") => *name,
                _ => return None,
            };
            if name != "_"
                && (!ident(name)
                    || name == "λ"
                    || env.contains_key(name)
                    || params.iter().any(|n| n == name))
            {
                return None;
            }
            params.push(name.to_owned());
            args = &args[n..];
        }
        w = outer(&rest[dot + 1..]);
    }
    (params.len() == arity && !w.is_empty() && w.last() != Some(&"×")).then_some((params, w))
}

impl<'a> Catalog<'a> {
    pub(super) fn resolve<'b>(
        &self,
        frame: &Frame,
        w: Words<'b>,
    ) -> Option<(&Definition<'a>, Words<'b>)> {
        if frame.env.contains_key(w.first()?) {
            return None;
        }
        match frame.def {
            Some(d) => self.nested(&d.origin, &frame.env, w),
            None => self.direct(self.scopes.get(frame.file)?, w),
        }
    }

    pub(super) fn bind(
        &self,
        frame: &Frame,
        d: &Definition,
        tail: Words,
        out: &mut Expansion,
        fields: &Fields,
    ) -> Option<Vec<String>> {
        let env = (!frame.direct).then_some(&frame.env);
        if out.records.is_empty()
            && d.arms.is_none()
            && !d.slots.iter().any(Option::is_some)
            && !tail.contains(&"(")
        {
            return arguments(tail, env, fields);
        }
        let Some(items) = split(tail) else {
            return arguments(tail, env, fields);
        };
        let mut args = vec![];
        let start = frame.common(d);
        for (i, arg) in items.into_iter().enumerate() {
            if let Some(Some(n)) = d.slots.get(i + start) {
                if let Some(handle) = self.capture(frame, arg, *n, out, fields) {
                    args.push(handle);
                    continue;
                }
            }
            if !matches!(d.slots.get(i + start), Some(Some(_)))
                && (arg.first() == Some(&"(")
                    || d.arms
                        .as_ref()
                        .is_some_and(|c| c.index + d.params.len() == i + start))
            {
                if let Some(v) = self.value(frame, arg, out, fields) {
                    args.push(v);
                    continue;
                }
                if let Some(handle) = out.constructor(
                    outer(arg),
                    &frame.env,
                    d.arms
                        .as_ref()
                        .filter(|c| c.index + d.params.len() == i + start),
                ) {
                    args.push(handle);
                    continue;
                }
            }
            let mut one = arguments(arg, env, fields)?;
            // An existing handle rejected for arity must not be forwarded
            // to a slot of another type as an ordinary path.
            if one.len() != 1 || one[0].starts_with("#fn:") {
                return None;
            }
            args.push(out.project(one.pop()?));
        }
        Some(args)
    }

    fn capture(
        &self,
        frame: &Frame,
        expr: Words,
        arity: usize,
        out: &mut Expansion,
        fields: &Fields,
    ) -> Option<String> {
        let w = outer(expr);
        if let [var] = w {
            if let Some(handle) = frame.env.get(var) {
                return (out.callback(handle)?.arity() == arity).then(|| handle.to_string());
            }
        }
        if w.first() != Some(&"λ") {
            if let Some((target, tail)) = self.resolve(frame, w).filter(|(d, _)| d.predicate()) {
                let mut given = frame.prefix(target);
                for arg in split(tail)? {
                    if let Some(p) = self.value(frame, arg, out, fields) {
                        given.push(p);
                    } else {
                        given.extend(
                            arguments(arg, Some(&frame.env), fields)?
                                .into_iter()
                                .map(|p| out.project(p)),
                        );
                    }
                }
                if target.arity() != given.len() + arity {
                    return None;
                }
                return out.save(Closure::Named {
                    file: target.origin.path.clone(),
                    name: target.origin.name.clone(),
                    given,
                    remaining: arity,
                });
            }
        }
        let (params, body) = lambda(w, arity, &frame.env)?;
        if body.len() > 4096 {
            return None;
        }
        let env = frame
            .env
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        out.save(Closure::Lambda {
            file: frame.file.to_owned(),
            owner: frame.def.map(|d| d.origin.name.clone()),
            params,
            body: body.iter().map(|t| t.to_string()).collect(),
            env,
        })
    }

    pub(super) fn invoke(
        &self,
        closure: &Closure,
        args: &[String],
        out: &mut Expansion,
        fields: &Fields,
        depth: usize,
    ) -> Option<()> {
        if depth >= super::MAX_DEPTH
            || out.calls >= super::MAX_CALLS
            || args.len() != closure.arity()
        {
            return None;
        }
        match closure {
            Closure::Named {
                file, name, given, ..
            } => {
                let target = self.definition(file, name)?;
                let mut actual = given.clone();
                actual.extend_from_slice(args);
                self.expand(target, &actual, out, fields, depth)
            }
            Closure::Lambda {
                file,
                owner,
                params,
                env,
                body,
            } => {
                out.calls += 1;
                let def = match owner {
                    Some(name) => Some(self.definition(file, name)?),
                    None => None,
                };
                let mut local: Env = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
                for (param, arg) in params.iter().zip(args) {
                    if param != "_" {
                        local.insert(param, arg);
                    }
                }
                let w: Vec<_> = body.iter().map(String::as_str).collect();
                let frame = Frame {
                    direct: false,
                    file,
                    def,
                    env: local,
                    forwarded: &[],
                };
                for term in conjuncts(&w) {
                    self.term(&frame, term, out, fields, depth)?;
                }
                Some(())
            }
        }
    }
}
