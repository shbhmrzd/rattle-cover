//! Track post-state paths. A read of the corresponding old state is input only.
use super::{find_top, outer, record, uncertain, Evidence, Fields, Words};

// Tuple structs use AnTT field-N names, while ordinary tuples use .N.
fn path_end(w: Words, start: usize) -> usize {
    let mut i = start + 1;
    while w.get(i) == Some(&".") && i + 1 < w.len() {
        i += 2;
        if w[i - 1] == "field"
            && w.get(i) == Some(&"-")
            && w.get(i + 1)
                .is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()))
        {
            i += 2;
        }
    }
    i
}

pub(super) fn projection(w: Words) -> Option<String> {
    let w = outer(w);
    (path_end(w, 0) == w.len()).then(|| w.join(""))
}

pub(crate) fn in_tree(key: &str, path: &str) -> bool {
    key == path
        || key
            .strip_prefix(path)
            .is_some_and(|tail| tail.starts_with('.'))
}

pub(crate) fn mark_tree(fields: &mut Fields, path: &str, value: Evidence) {
    for (key, old) in fields.iter_mut() {
        if in_tree(key, path) {
            *old = (*old).max(value);
        }
    }
}

// Return whether a post-state value was read. Unknown evidence is restricted
// to that subtree so one opaque helper cannot obscure an unrelated omission.
pub(super) fn references(fields: &mut Fields, term: Words, evidence: Evidence) -> bool {
    let mut found = false;
    let mut i = 0;
    while i < term.len() {
        let name = term[i];
        let start = i;
        i = path_end(term, i);
        if name != "result" && !fields.keys().any(|k| k.split('.').next() == Some(name)) {
            continue;
        }
        let path = term[start..i].join("");
        if name != "result" && i != start + 1 && term[start + 2] != "new" {
            continue;
        }
        found = true;
        if fields.contains_key(&path) {
            record(fields, &path, evidence);
        } else if fields.keys().any(|k| in_tree(k, &path)) {
            mark_tree(fields, &path, Evidence::Unknown);
        } else if let Some((_, status)) = fields.iter_mut().find(|(k, _)| in_tree(&path, k)) {
            // An unrecognized projection below a whole value says nothing
            // about that value's siblings.
            *status = (*status).max(Evidence::Unknown);
        } else {
            mark_tree(fields, name, Evidence::Unknown);
        }
    }
    found
}

pub(crate) fn preserved(new: &str, old: &str) -> bool {
    let mut a = new.split('.');
    let mut b = old.split('.');
    let root = a.next();
    root != Some("result")
        && root == b.next()
        && a.next() == Some("new")
        && b.next() == Some("old")
        && a.eq(b)
}

fn equality(fields: &mut Fields, lhs: Words, rhs: Words) {
    let Some(k) = projection(lhs) else {
        return;
    };
    if projection(rhs).is_some_and(|old| preserved(&k, &old)) {
        mark_tree(fields, &k, Evidence::Preserved);
    } else if !rhs.is_empty()
        && !rhs.contains(&"≡")
        && !references(fields, rhs, Evidence::Mentioned)
    {
        // An equality for a complete record also constrains its descendants.
        // Opaque predicate calls remain unknown.
        mark_tree(fields, &k, Evidence::Equality);
    }
}

// A guarded update can list two possible values. Treat only this narrow
// disjunction as a mention. Neither equality holds on every return.
fn update_choice(fields: &Fields, expr: Words) -> Option<String> {
    let at = find_top(expr, "⊎")?;
    let a = outer(&expr[..at]);
    let b = outer(&expr[at + 1..]);
    for (keep, replace) in [(a, b), (b, a)] {
        let Some(eq) = find_top(keep, "≡") else {
            continue;
        };
        let Some(new) = projection(&keep[..eq]) else {
            continue;
        };
        let Some(old) = projection(&keep[eq + 1..]) else {
            continue;
        };
        let [target @ .., "≡", input] = replace else {
            continue;
        };
        if fields.contains_key(&new)
            && preserved(&new, &old)
            && projection(target).as_ref() == Some(&new)
            && input.starts_with(char::is_alphabetic)
            && input.chars().all(|c| c.is_alphanumeric() || c == '_')
            && !matches!(*input, "self" | "result")
            && !fields.keys().any(|k| k.split('.').next() == Some(*input))
        {
            return Some(new);
        }
    }
    None
}

pub(super) fn inspect(fields: &mut Fields, expr: Words) {
    let expr = outer(expr);
    if expr.is_empty() {
        uncertain(fields);
        return;
    }
    if expr.contains(&"⊎") || expr.contains(&"→") {
        if let Some(field) = update_choice(fields, expr) {
            record(fields, &field, Evidence::Mentioned);
            return;
        }
        references(fields, expr, Evidence::Unknown);
        return;
    }
    let mut rest = expr;
    loop {
        let end = find_top(rest, "×").unwrap_or(rest.len());
        let term = outer(&rest[..end]);
        references(fields, term, Evidence::Mentioned);
        if let Some(pos) = find_top(term, "≡") {
            let (a, b) = (outer(&term[..pos]), outer(&term[pos + 1..]));
            equality(fields, a, b);
            equality(fields, b, a);
        }
        if end == rest.len() {
            break;
        }
        rest = &rest[end + 1..];
    }
}
