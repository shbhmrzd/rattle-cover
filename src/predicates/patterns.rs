//! Match one constructor column, keeping branch-local names separate.
//! A symbolic payload is usable in guards, never a field of the scrutinee.
use super::{conjuncts, ident, path, Catalog, Env, Expansion, Frame};
use crate::{find_top, next, outer, Evidence, Fields, Words};
use std::collections::BTreeSet;

pub(super) struct Cases<'a> {
    pub index: usize,
    arms: Vec<Arm<'a>>,
}

struct Arm<'a> {
    tag: String,
    params: Vec<&'a str>,
    payload: Vec<&'a str>,
    body: Vec<&'a str>,
}

fn constructor_tag(w: Words) -> Option<(String, usize)> {
    let (name, n) = path(w, None)?;
    if let Some((module, variant)) = name.rsplit_once('.') {
        if !module.starts_with(char::is_uppercase) || !ident(variant) {
            return None;
        }
    } else if !matches!(
        name.as_str(),
        "Ok" | "Err" | "Some" | "None" | "some" | "none" | "true" | "false"
    ) {
        return None;
    }
    Some((name, n))
}

fn family(name: &str) -> &str {
    name.rsplit_once('.').map_or_else(
        || match name {
            "Some" | "None" => "Option",
            "some" | "none" => "option",
            "Ok" | "Err" => "Result",
            "true" | "false" => "Bool",
            _ => "",
        },
        |(prefix, _)| prefix,
    )
}

fn valid_arity(name: &str, n: usize) -> bool {
    match name {
        "None" | "none" | "Option.none" | "Option.None" | "true" | "false" | "Bool.true"
        | "Bool.false" => n == 0,
        "Some" | "some" | "Option.Some" | "Option.some" | "Ok" | "Err" | "Result.Ok"
        | "Result.Err" => n == 1,
        _ => n <= 8,
    }
}

fn pattern<'a>(
    mut w: &[&'a str],
    body: Vec<&'a str>,
    mut used: BTreeSet<&'a str>,
) -> Option<(usize, Arm<'a>)> {
    let mut selected = None;
    let mut params = vec![];
    if body.is_empty() || body.last() == Some(&"×") || find_top(&body, "=").is_some() {
        return None;
    }
    while !w.is_empty() {
        let n = if w[0] == "(" {
            next(w, 0)
        } else if w[0] == "_" {
            1
        } else {
            path(w, None)?.1
        };
        let item = if w[0] == "(" && n >= 2 && w[n - 1] == ")" {
            &w[1..n - 1]
        } else {
            &w[..n]
        };
        if let Some((name, start)) = constructor_tag(item) {
            if selected.is_some() || !valid_arity(&name, item.len() - start) {
                return None;
            }
            selected = Some((params.len(), name, item[start..].to_vec()));
            params.push("_");
        } else {
            let [var] = item else { return None };
            params.push(*var);
        }
        w = &w[n..];
    }
    let (index, tag, payload) = selected?;
    for &p in params.iter().chain(&payload) {
        if p != "_" && (!ident(p) || constructor_tag(&[p]).is_some() || !used.insert(p)) {
            return None;
        }
    }
    Some((
        index,
        Arm {
            tag,
            params,
            payload,
            body,
        },
    ))
}

impl<'a> Cases<'a> {
    fn new(rows: Vec<(usize, Arm<'a>)>) -> Option<Self> {
        if !(2..=32).contains(&rows.len()) {
            return None;
        }
        let (index, first) = rows.first()?;
        let mut tags = BTreeSet::new();
        for (i, a) in &rows {
            if i != index
                || a.params.len() != first.params.len()
                || family(&a.tag) != family(&first.tag)
                || !tags.insert(a.tag.as_str())
            {
                return None;
            }
        }
        // Do not mix spellings that might be aliases of the same case.
        if let Some(required) = match first.tag.as_str() {
            "none" | "some" => Some(["none", "some"]),
            "Some" | "None" => Some(["Some", "None"]),
            "Ok" | "Err" => Some(["Ok", "Err"]),
            "true" | "false" => Some(["true", "false"]),
            "Option.some" | "Option.none" => Some(["Option.some", "Option.none"]),
            "Option.Some" | "Option.None" => Some(["Option.Some", "Option.None"]),
            "Result.Ok" | "Result.Err" => Some(["Result.Ok", "Result.Err"]),
            "Bool.true" | "Bool.false" => Some(["Bool.true", "Bool.false"]),
            _ if matches!(family(&first.tag), "Option" | "Result" | "Bool") => return None,
            _ => None,
        } {
            if tags != BTreeSet::from(required) {
                return None;
            }
        }
        Some(Self {
            index: *index,
            arms: rows.into_iter().map(|(_, arm)| arm).collect(),
        })
    }

    pub(super) fn equations(
        name: &str,
        slots: &[Option<usize>],
        eqs: Vec<Vec<&'a str>>,
        scope: BTreeSet<&'a str>,
    ) -> Option<Self> {
        let mut rows = vec![];
        for eq in eqs {
            let at = find_top(&eq, "=")?;
            if eq.first() != Some(&name) || at < 2 {
                return None;
            }
            let (i, a) = pattern(&eq[1..at], eq[at + 1..].to_vec(), scope.clone())?;
            if a.params.len() != slots.len() || slots[i].is_some() {
                return None;
            }
            rows.push((i, a));
        }
        let cases = Self::new(rows)?;
        // A two-way callback dispatcher must feed its own payload to the
        // selected callback. Unbound or cross-wired callbacks are opaque.
        if cases.index == 0 && matches!(slots, [None, Some(_), Some(_)]) {
            let mut seen = BTreeSet::new();
            for arm in &cases.arms {
                let choice = match arm.params[1..] {
                    ["_", p] if p != "_" => 2,
                    [p, "_"] if p != "_" => 1,
                    _ => return None,
                };
                if !seen.insert(choice)
                    || slots[choice] != Some(arm.payload.len())
                    || arm.body.first() != Some(&arm.params[choice])
                    || arm.body[1..] != arm.payload
                    || arm.payload.contains(&"_")
                {
                    return None;
                }
            }
        }
        Some(cases)
    }

    fn inline(mut w: Words<'a>, env: &Env<'a>) -> Option<Self> {
        let mut rows = vec![];
        w = w.strip_prefix(&["|"]).unwrap_or(w);
        while !w.is_empty() {
            let n = find_top(w, "|").unwrap_or(w.len());
            let at = find_top(&w[..n], "↦")?;
            let head = &w[..at];
            let (name, k) = constructor_tag(head)?;
            let payload = head[k..].to_vec();
            if !valid_arity(&name, payload.len()) || at + 1 == n || rows.len() >= 32 {
                return None;
            }
            let mut used = BTreeSet::new();
            if payload.iter().any(|v| {
                *v != "_"
                    && (!ident(v)
                        || constructor_tag(&[v]).is_some()
                        || env.contains_key(v)
                        || !used.insert(v))
            }) {
                return None;
            }
            let body = w[at + 1..n].to_vec();
            if n + 1 == w.len()
                || body.last() == Some(&"×")
                || find_top(&body, "↦").is_some()
                || find_top(&body, "=").is_some()
            {
                return None;
            }
            rows.push((
                0,
                Arm {
                    tag: name,
                    params: vec![],
                    payload,
                    body,
                },
            ));
            w = w.get(n + 1..).unwrap_or_default();
        }
        Self::new(rows)
    }
}

impl Catalog<'_> {
    pub(super) fn match_cases(
        &self,
        cases: &Cases,
        frame: &Frame,
        args: &[String],
        out: &mut Expansion,
        fields: &Fields,
        depth: usize,
    ) -> Option<()> {
        let value = args.get(cases.index)?;
        let known = out.variant(value).or_else(|| {
            matches!(
                value.as_str(),
                "true" | "false" | "none" | "None" | "Option.none"
            )
            .then(|| (value.clone(), Vec::new()))
        });
        // A known application selects one equation. A symbolic match
        // supplies positive guarded evidence only, even for nullary cases.
        if known.is_none() {
            for p in args
                .iter()
                .map(String::as_str)
                .chain(frame.env.values().copied())
            {
                out.read(p.to_owned(), Evidence::Unknown);
            }
        }
        if known.is_none() && value.starts_with('#') {
            return Some(());
        }
        let mut hit = false;
        for arm in &cases.arms {
            let values = if let Some((tag, actual)) = &known {
                if *tag != arm.tag {
                    continue;
                }
                if actual.len() != arm.payload.len() {
                    return None;
                }
                actual.clone()
            } else {
                if value.len() > 512 {
                    return None;
                }
                out.under.push(format!("{value} matches {}", arm.tag));
                (0..arm.payload.len())
                    .map(|i| format!("payload({value}, {}, {i})", arm.tag))
                    .collect()
            };
            hit = true;
            let mut env = frame.env.clone();
            for (&k, v) in arm
                .params
                .iter()
                .zip(args)
                .chain(arm.payload.iter().zip(&values))
            {
                if k != "_" {
                    env.insert(k, v);
                }
            }
            let arm_frame = Frame {
                env,
                forwarded: &[],
                direct: false,
                def: frame.def,
                file: frame.file,
            };
            for t in conjuncts(&arm.body) {
                self.term(&arm_frame, t, out, fields, depth + 1)?;
            }
            if known.is_none() {
                out.under.pop();
            }
        }
        hit.then_some(())
    }

    pub(super) fn eliminate(
        &self,
        frame: &Frame,
        w: Words,
        out: &mut Expansion,
        fields: &Fields,
        depth: usize,
    ) -> Option<()> {
        let ["elim", rest @ ..] = w else {
            return None;
        };
        let at = find_top(rest, "[")?;
        if next(rest, at) != rest.len() || rest.last() != Some(&"]") {
            return None;
        }
        let cases = Cases::inline(&rest[at + 1..rest.len() - 1], &frame.env)?;
        let operand = outer(&rest[..at]);
        let value = if let Some(value) = out.constructor(operand, &frame.env, Some(&cases)) {
            value
        } else {
            let (value, n) = path(operand, Some(&frame.env))?;
            if n != operand.len() {
                return None;
            }
            value
        };
        self.match_cases(&cases, frame, &[value], out, fields, depth)
    }
}

impl Expansion {
    pub(super) fn variant(&self, key: &str) -> Option<(String, Vec<String>)> {
        self.variants
            .get(key.strip_prefix("#case:")?.parse::<usize>().ok()?)
            .cloned()
    }

    pub(super) fn constructor(
        &mut self,
        w: Words,
        env: &Env,
        expected: Option<&Cases>,
    ) -> Option<String> {
        let (name, n) = constructor_tag(w)?;
        if env.contains_key(w.first()?) || self.variants.len() >= super::MAX_CALLS {
            return None;
        }
        // Qualified custom constructors need an exact arm in the
        // predicate receiving this argument. Never match by suffix.
        if let Some(cases) = expected {
            if !cases.arms.iter().any(|arm| arm.tag == name) {
                return None;
            }
        } else if !matches!(family(&name), "Option" | "option" | "Result" | "Bool") {
            return None;
        }
        let mut args = vec![];
        let mut rest = &w[n..];
        while !rest.is_empty() {
            let (v, k) = if rest[0] == "(" {
                let end = next(rest, 0);
                let arg = outer(&rest[..end]);
                let (p, len) = path(arg, Some(env))?;
                if len != arg.len() {
                    return None;
                }
                (p, end)
            } else {
                path(rest, Some(env))?
            };
            let v = self.project(v);
            if v.starts_with('#') || args.len() >= 8 {
                return None;
            }
            args.push(v);
            rest = &rest[k..];
        }
        if !valid_arity(&name, args.len()) {
            return None;
        }
        let id = format!("#case:{}", self.variants.len());
        self.variants.push((name, args));
        Some(id)
    }
}
