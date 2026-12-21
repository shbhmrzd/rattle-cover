//! Extract only a recognized spec's postcondition. The other lambda bodies
//! constrain effects, termination or inputs and cannot cover an output.
use crate::{evaluate, find_top, next, outer, shapes::parts, Branch, Words};
use std::collections::BTreeSet;

pub(crate) struct Triple<'a> {
    pub kind: &'a str,
    // None delegates explicitly to the ordinary ensures clauses.
    pub post: Option<Words<'a>>,
}

fn lambda<'a>(w: Words<'a>) -> Option<(Words<'a>, Words<'a>)> {
    let rest = outer(w).strip_prefix(&["λ"])?;
    let dot = find_top(rest, ".")?;
    let body = &rest[dot + 1..];
    (dot > 0 && !body.is_empty()).then_some((&rest[..dot], body))
}

pub(crate) fn parameter<'a>(p: Words<'a>) -> Option<&'a str> {
    match p {
        [name, ":", ..] | ["mut", name, ":", ..] => Some(name),
        [.., "self"] => Some("self"),
        _ => None,
    }
}

fn triple<'a>(w: Words<'a>, run: &'a str, params: &[&str]) -> Option<Triple<'a>> {
    let (&kind, mut w) = outer(w).split_first()?;
    let count = match kind {
        "partial" | "total" => 2,
        "total_if" => 3,
        "limited_to" => 1,
        _ => return None,
    };
    for n in 0..count {
        if n + 1 == count && w.first() == Some(&"requires") && kind != "limited_to" {
            w = &w[1..];
            continue;
        }
        if w.first() != Some(&"(") {
            return None;
        }
        let end = next(w, 0);
        let (binders, _) = lambda(&w[..end])?;
        if binders.len() != params.len() + 1 {
            return None;
        }
        w = &w[end..];
    }
    if kind == "limited_to" {
        return (w == ["this", "-", "clauses", run]).then_some(Triple { kind, post: None });
    }
    let post = w.strip_prefix(&[run])?;
    if post == ["ensures"] {
        return Some(Triple { kind, post: None });
    }
    let (names, body) = lambda(post)?;
    let (_, names) = names.split_first()?;
    if names.len() != params.len() + 1 {
        return None;
    }
    for (bound, expected) in names
        .iter()
        .copied()
        .zip(params.iter().copied().chain(["result"]))
    {
        // A discarded binder cannot provide evidence for that output.
        if bound != expected && (bound != "_" || (expected != "_" && body.contains(&expected))) {
            return None;
        }
    }
    Some(Triple {
        kind,
        post: Some(body),
    })
}

pub(crate) fn parse<'a>(spec: Words<'a>, params: Words<'a>) -> Option<Vec<Triple<'a>>> {
    let (names, body) = lambda(spec)?;
    let [run] = names else { return None };
    let params = parts(params).map(parameter).collect::<Option<Vec<_>>>()?;
    let mut rest = outer(body);
    let mut triples = Vec::new();
    loop {
        let end = find_top(rest, "×").unwrap_or(rest.len());
        triples.push(triple(&rest[..end], run, &params)?);
        if end == rest.len() {
            break;
        }
        rest = &rest[end + 1..];
    }
    if triples.len() > 1 && triples.iter().any(|t| t.post.is_none()) {
        return None;
    }
    Some(triples)
}

pub(crate) fn outcomes(
    keys: &[String],
    params: Words,
    clauses: &[(usize, Words)],
    triples: &[(usize, Triple)],
    line: usize,
) -> Result<(Vec<Branch>, BTreeSet<String>), ()> {
    let mut trait_members = BTreeSet::new();
    let mut analyze_post = |post: &[(usize, Words)], at| {
        for (_, term) in post {
            for group in term.windows(3) {
                if group[0].starts_with("result-") && group[1] == "." {
                    trait_members.insert(group.concat());
                }
            }
        }
        evaluate(keys, params, post, at)
    };
    let branches = if triples.is_empty() {
        analyze_post(clauses, line)
    } else {
        let mut branches = Vec::new();
        for (idx, (at, t)) in triples.iter().enumerate() {
            // Each conjunct can have its own precondition. Never combine its
            // guarantees with those of another triple.
            let mut rows = if let Some(post) = t.post {
                if !clauses.is_empty() {
                    return Err(());
                }
                analyze_post(&[(*at, post)], *at)
            } else {
                analyze_post(clauses, line)
            };
            if triples.len() > 1 {
                for row in &mut rows {
                    row.condition = format!("triple {} ({}) / {}", idx + 1, t.kind, row.condition);
                }
            }
            branches.extend(rows);
        }
        branches
    };
    Ok((branches, trait_members))
}
