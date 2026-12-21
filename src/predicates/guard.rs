//! Recognize explicit implication chains. Keep the actual paths in the
//! displayed guard and never turn a conclusion into an unconditional read.
use super::{ident, Env};
use crate::{find_top, outer, Words};
use std::collections::BTreeSet;

pub(super) struct Guard<'a> {
    pub premises: Vec<Words<'a>>,
    pub display: String,
    pub conclusion: Words<'a>,
}

pub(super) fn implication<'a>(mut w: Words<'a>, env: &Env) -> Option<Guard<'a>> {
    let mut names = BTreeSet::new();
    let mut premises = vec![];
    let mut display = vec![];
    let mut grounded = false;
    while let Some(at) = find_top(w, "→") {
        if at == 0 || at + 1 >= w.len() || premises.len() >= 8 {
            return None;
        }
        let left = &w[..at];
        let test = outer(left);
        if test.is_empty() {
            return None;
        }
        if let ["(", name, ":", ty, ")"] = left {
            if !ident(name)
                || !ident(ty)
                || env.contains_key(name)
                || env.contains_key(ty)
                || !names.insert(*name)
            {
                return None;
            }
            display.push(format!("({name} : {ty})"));
        } else {
            let mut printed = vec![];
            for (i, &t) in test.iter().enumerate() {
                if matches!(
                    t,
                    "λ" | "let" | "where" | "case" | "match" | "if" | "record" | "Σ" | "∀" | "∃"
                ) || !(ident(t)
                    || t.bytes().all(|c| c.is_ascii_digit())
                    || (i == 0 && t == "¬" && test.get(1) == Some(&"("))
                    || matches!(
                        t,
                        "." | "(" | ")" | "≡" | "<" | ">" | "≥" | "≤" | "+" | "-" | "^" | "×"
                    ))
                {
                    return None;
                }
                if i == 0 || test[i - 1] != "." {
                    if let Some(&actual) = env.get(t) {
                        if actual.starts_with('#') {
                            return None;
                        }
                        grounded = true;
                        printed.push(actual);
                        continue;
                    }
                }
                printed.push(t);
            }
            display.push(
                printed
                    .join(" ")
                    .replace(" . ", ".")
                    .replace("( ", "(")
                    .replace(" )", ")"),
            );
        }
        premises.push(test);
        w = outer(&w[at + 1..]);
    }
    if !grounded
        || w.is_empty()
        || w.contains(&"⊎")
        || w.first() == Some(&"λ")
        || w.last() == Some(&"×")
    {
        return None;
    }
    Some(Guard {
        premises,
        display: display.join(" → "),
        conclusion: w,
    })
}
