//! Recognize a small set of quantified and input-guarded postconditions.
//! Never infer that a set of input tests is exhaustive.
use crate::{
    evidence::projection, find_top, outer, record, shapes::parts, Evidence, Fields, Words,
};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) type Conditions = BTreeMap<String, BTreeSet<String>>;

fn ident(name: &str) -> bool {
    name.starts_with(char::is_alphabetic) && name.chars().all(|c| c.is_alphanumeric() || c == '_')
}

fn by_value(params: Words, name: &str) -> bool {
    parts(params).any(|p| match p {
        ["self"] | ["mut", "self"] => name == "self",
        [n, ":", ty, ..] | ["mut", n, ":", ty, ..] => *n == name && *ty != "&",
        _ => false,
    })
}

fn equation<'a>(expr: Words<'a>, var: &str) -> Option<&'a str> {
    match outer(expr) {
        [a, "≡", b] if *a == var && *b != var => Some(b),
        [a, "≡", b] if *b == var && *a != var => Some(a),
        _ => None,
    }
}

fn quantified(fields: &mut Fields, params: Words, expr: Words) -> Option<()> {
    let at = find_top(expr, "→")?;
    let [var, ":", ty @ ..] = outer(&expr[..at]) else {
        return None;
    };
    if !ident(var)
        || matches!(*var, "result" | "self" | "io")
        || params.contains(var)
        || !fields
            .keys()
            .any(|k| k == "result" || k.starts_with("result."))
    {
        return None;
    }
    let rest = outer(&expr[at + 1..]);
    let arrow = find_top(rest, "→")?;
    let premise = outer(&rest[..arrow]);
    let conclusion = outer(&rest[arrow + 1..]);
    match ty {
        // Instantiate the binder with the input itself. The premise is
        // reflexive, so the equality applies to every field of the result.
        [t] if ident(t) => {
            let input = equation(premise, var)?;
            if !by_value(params, input) || equation(conclusion, var)? != "result" {
                return None;
            }
            for (key, evidence) in fields.iter_mut() {
                if key == "result" || key.starts_with("result.") {
                    *evidence = (*evidence).max(Evidence::Equality);
                }
            }
        }
        // A predicate transfer names a scalar result but writes no equality.
        [t, "→", "Type", level] if ident(t) && level.bytes().all(|c| c.is_ascii_digit()) => {
            let [p, input] = premise else {
                return None;
            };
            if p != var
                || !by_value(params, input)
                || conclusion != [*var, "result"]
                || !fields.contains_key("result")
            {
                return None;
            }
            record(fields, "result", Evidence::Mentioned);
        }
        _ => return None,
    }
    Some(())
}

fn input_guard(w: Words, params: Words, fields: &Fields) -> bool {
    // Keep only names, projections and a single comparison or named spec
    // predicate. A guard that reads any final state is not an input test.
    let mut input = false;
    let mut comparisons = 0;
    for (i, &t) in w.iter().enumerate() {
        if t == "result" || t == "λ" || w.get(i + 1..i + 3) == Some(&[".", "new"]) {
            return false;
        }
        if matches!(t, "≤" | "≥" | "<" | ">") {
            if i == 0 || i + 1 == w.len() {
                return false;
            }
            comparisons += 1;
        } else if !matches!(t, "." | "(" | ")" | "-")
            && !ident(t)
            && !t.bytes().all(|c| c.is_ascii_digit())
        {
            return false;
        }
        if i == 0 || w[i - 1] != "." {
            if fields.keys().any(|k| k.split('.').next() == Some(t))
                && w.get(i + 1..i + 3) != Some(&[".", "old"])
            {
                return false;
            }
            input |= parts(params).any(|p| crate::spec::parameter(p) == Some(t));
        }
    }
    input
        && (comparisons == 1
            || (comparisons == 0 && matches!(w, ["specs", ".", name, _, ..] if ident(name))))
}

fn conjuncts<'a>(mut w: Words<'a>) -> impl Iterator<Item = Words<'a>> {
    std::iter::from_fn(move || {
        if w.is_empty() {
            return None;
        }
        let end = find_top(w, "×").unwrap_or(w.len());
        let term = outer(&w[..end]);
        w = w.get(end + 1..).unwrap_or_default();
        Some(term)
    })
}

fn guarded(fields: &Fields, params: Words, expr: Words) -> Option<Conditions> {
    if expr.last() == Some(&"×") {
        return None;
    }
    let mut found = Conditions::new();
    // An unparenthesized implication scopes over the conjunction to its right.
    let terms = if find_top(expr, "→").is_some() {
        vec![expr]
    } else {
        conjuncts(expr).collect()
    };
    for term in terms {
        let arrow = find_top(term, "→")?;
        let guard = outer(&term[..arrow]);
        if !input_guard(guard, params, fields) {
            return None;
        }
        let conclusion = outer(&term[arrow + 1..]);
        if conclusion.is_empty() || conclusion.last() == Some(&"×") {
            return None;
        }
        let display = guard
            .join(" ")
            .replace(" . ", ".")
            .replace("( ", "(")
            .replace(" )", ")");
        for eq in conjuncts(conclusion) {
            let at = find_top(eq, "≡")?;
            let target = projection(&eq[..at])?;
            let rhs = &eq[at + 1..];
            if !fields.contains_key(&target)
                || rhs.is_empty()
                || rhs.iter().any(|s| {
                    matches!(
                        *s,
                        "→" | "λ" | "⊎" | "×" | "≡" | "result" | "new" | "↦" | ":"
                    )
                })
            {
                return None;
            }
            found.entry(target).or_default().insert(display.clone());
        }
    }
    (!found.is_empty()).then_some(found)
}

pub(crate) fn inspect(
    fields: &mut Fields,
    conditions: &mut Conditions,
    params: Words,
    clause: Words,
) -> bool {
    if !clause.contains(&"→") {
        return false;
    }
    if quantified(fields, params, clause).is_some() {
        return true;
    }
    let Some(found) = guarded(fields, params, clause) else {
        return false;
    };
    for (field, guards) in found {
        record(fields, &field, Evidence::Conditional);
        conditions.entry(field).or_default().extend(guards);
    }
    true
}
