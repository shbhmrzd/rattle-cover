//! Resolve simple record builders without assigning the identity of a
//! complete record to any one of its components.
use super::{arguments, ident, path, Catalog, Env, Expansion, Frame};
use crate::{find_top, next, outer, Fields, Words};
use std::collections::BTreeMap;

pub(super) struct Record {
    members: BTreeMap<String, String>,
    inputs: Vec<String>,
    display: String,
}

impl Expansion {
    fn record(&self, key: &str) -> Option<&Record> {
        self.records
            .get(key.strip_prefix("#record:")?.parse::<usize>().ok()?)
    }

    pub(super) fn inputs(&self, key: &str) -> Option<&[String]> {
        Some(&self.record(key)?.inputs)
    }

    // Only an exact declared member can be projected. Keep unmatched
    // fields opaque, including suffixes of a computed member.
    pub(super) fn project(&self, p: String) -> String {
        if !p.starts_with("#record:") {
            return p;
        }
        if let Some((root, rest)) = p.split_once('.') {
            let (member, suffix) = rest.split_once('.').unwrap_or((rest, ""));
            if let Some(actual) = self.record(root).and_then(|r| r.members.get(member)) {
                return if suffix.is_empty() {
                    actual.to_owned()
                } else {
                    format!("{actual}.{suffix}")
                };
            }
        }
        p
    }

    pub(super) fn display<'a>(&'a self, p: &'a str) -> &'a str {
        self.record(p).map_or(p, |r| &r.display)
    }
}

fn members(mut w: Words, env: &Env) -> Option<BTreeMap<String, String>> {
    let ["record", "{", .., "}"] = w else {
        return None;
    };
    if next(w, 1) != w.len() {
        return None;
    }
    w = &w[2..w.len() - 1];
    let mut members = BTreeMap::new();
    let mut seen = std::collections::BTreeSet::new();
    while !w.is_empty() {
        let [key, "=", tail @ ..] = w else {
            return None;
        };
        if !ident(key) || !seen.insert(key) || seen.len() > 32 {
            return None;
        }
        let end = find_top(tail, ";").unwrap_or(tail.len());
        let value = outer(&tail[..end]);
        if value.is_empty() || find_top(value, "=").is_some() {
            return None;
        }
        // A sibling can be computed by an opaque function. Such a
        // member has no alias, and the inputs remain protected.
        if let Some((p, n)) = path(value, Some(env)) {
            if n == value.len() && !p.starts_with('#') {
                members.insert(key.to_string(), p);
            }
        }
        w = tail.get(end + 1..).unwrap_or_default();
    }
    (!members.is_empty()).then_some(members)
}

impl Catalog<'_> {
    // Resolve an explicit projection or a public record builder used
    // as a value argument. Never execute arbitrary value functions.
    pub(super) fn value(
        &self,
        frame: &Frame,
        w: Words,
        out: &mut Expansion,
        fields: &Fields,
    ) -> Option<String> {
        if let Some((p, Some(origin))) = self.projection(frame, w) {
            out.note(origin);
            return Some(out.project(p));
        }
        if out.records.len() >= super::MAX_CALLS {
            return None;
        }
        let (maker, tail) = self.resolve(frame, outer(w)).filter(|(d, _)| d.builder)?;
        let inputs: Vec<_> = arguments(tail, Some(&frame.env), fields)?
            .into_iter()
            .map(|v| out.project(v))
            .collect();
        if inputs.len() != maker.arity() || inputs.iter().any(|p| p.starts_with('#')) {
            return None;
        }
        let env = maker
            .params
            .iter()
            .copied()
            .zip(inputs.iter().map(String::as_str))
            .collect();
        let members = members(&maker.terms[0], &env)?;
        let display = format!("({} {})", maker.origin.name, inputs.join(" "));
        let id = format!("#record:{}", out.records.len());
        out.records.push(Record {
            members,
            inputs,
            display,
        });
        out.note(&maker.origin);
        Some(id)
    }
}
