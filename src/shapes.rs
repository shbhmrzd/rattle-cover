//! Resolve visible output paths from declarations in this file only.
use super::{find_top, next, Words};
use std::collections::{BTreeMap, BTreeSet};

fn primitive(t: &str) -> bool {
    matches!(
        t,
        "bool"
            | "u8"
            | "u16"
            | "u32"
            | "u64"
            | "u128"
            | "usize"
            | "i8"
            | "i16"
            | "i32"
            | "i64"
            | "i128"
            | "isize"
    )
}

fn tuple_fields(w: Words, prefix: &str) -> Option<Vec<String>> {
    match w {
        ["(", parts @ .., ")"] if parts.contains(&",") => {
            let parts = parts.strip_suffix(&[","]).unwrap_or(parts);
            let mut fields = vec![];
            for (i, part) in parts.split(|t| *t == ",").enumerate() {
                if !matches!(part,[ty] if primitive(ty)) {
                    return None;
                }
                fields.push(format!("{prefix}.{i}"));
            }
            (2..=12).contains(&fields.len()).then_some(fields)
        }
        _ => None,
    }
}

#[derive(Default)]
pub(super) struct Records<'a> {
    fields: BTreeMap<&'a str, Vec<(&'a str, &'a str)>>,
    opaque: BTreeSet<&'a str>,
}

fn parts<'a>(mut w: Words<'a>) -> impl Iterator<Item = Words<'a>> {
    std::iter::from_fn(move || {
        if w.is_empty() {
            return None;
        }
        let end = find_top(w, ",").unwrap_or(w.len());
        let item = &w[..end];
        w = w.get(end + 1..).unwrap_or_default();
        Some(item)
    })
}

fn fields<'a>(w: Words<'a>) -> Option<Vec<(&'a str, &'a str)>> {
    let mut out = Vec::new();
    for mut item in parts(w) {
        while item.starts_with(&["#", "["]) {
            item = &item[next(item, 1)..];
        }
        if let Some(rest) = item.strip_prefix(&["pub"]) {
            item = if rest.first() == Some(&"(") {
                &rest[next(rest, 0)..]
            } else {
                rest
            };
        }
        if item.first() == Some(&"ghost") {
            continue;
        }
        let [name, ":", ty] = item else {
            return None;
        };
        out.push((*name, *ty));
    }
    (!out.is_empty()).then_some(out)
}

impl<'a> Records<'a> {
    pub fn collect(w: Words<'a>) -> Self {
        let mut records = Self::default();
        let mut i = 0;
        while i < w.len() {
            match &w[i..] {
                ["struct", name, "{", ..] => {
                    let end = next(w, i + 2);
                    if let Some(items) = fields(&w[i + 3..end - 1]) {
                        if records.fields.insert(name, items).is_some() {
                            records.opaque.insert(name);
                        }
                    }
                    i = end;
                }
                ["impl", ..] => {
                    let end = find_top(&w[i..], "{").map_or(w.len(), |n| i + n);
                    let header = &w[i..end];
                    if let Some(at) = header.iter().position(|t| *t == "for") {
                        if header[..at].iter().any(|t| matches!(*t, "Model" | "Owns")) {
                            if let Some(name) = header.get(at + 1) {
                                records.opaque.insert(name);
                            }
                        }
                    }
                    i = if end < w.len() { next(w, end) } else { end };
                }
                _ => i = next(w, i),
            }
        }
        records
    }

    pub fn local(&self, name: &str) -> bool {
        self.fields.contains_key(name)
    }

    fn expand(&self, ty: &str, prefix: &str, depth: usize, keys: &mut Vec<String>) -> Option<()> {
        // Bound recursion and expansion on cyclic or highly repeated shapes.
        if depth > 16 || keys.len() >= 4096 || self.opaque.contains(ty) {
            return None;
        }
        if primitive(ty) {
            keys.push(prefix.to_owned());
            return Some(());
        }
        for (field, child) in self.fields.get(ty)? {
            self.expand(child, &format!("{prefix}.{field}"), depth + 1, keys)?;
        }
        Some(())
    }

    fn output(
        &self,
        binder: Words,
        ty: Words,
        owner: Option<&str>,
        prefix: &str,
        keys: &mut Vec<String>,
    ) -> Option<()> {
        // A generic name can shadow a file-local declaration.
        if ty.iter().any(|t| binder.contains(t) && self.local(t)) {
            return None;
        }
        match ty {
            ["Self"] => self.expand(owner?, prefix, 0, keys),
            [name] => self.expand(name, prefix, 0, keys),
            _ => {
                keys.extend(tuple_fields(ty, prefix)?);
                Some(())
            }
        }
    }

    pub fn outputs(
        &self,
        params: Words,
        ret: Words,
        owner: Option<&str>,
        binder: Words,
    ) -> Result<Vec<String>, &'static str> {
        let mut keys = Vec::new();
        if !matches!(ret, [] | ["(", ")"]) {
            self.output(binder, ret, owner, "result", &mut keys)
                .ok_or("unsupported result type or model")?;
        }
        for param in parts(params) {
            let (name, ref_ty) = match param {
                [name, ":", "&", rest @ ..] | ["mut", name, ":", "&", rest @ ..] => (*name, rest),
                ["&", rest @ ..] => ("self", rest),
                _ if param.windows(2).any(|p| p == ["&", "mut"]) => {
                    return Err("unsupported mutable parameter")
                }
                _ => continue,
            };
            let ref_ty = match ref_ty {
                ["'", _, rest @ ..] => rest,
                _ => ref_ty,
            };
            let ["mut", ty @ ..] = ref_ty else {
                continue;
            };
            let ty = if name == "self" && ty == ["self"] {
                &["Self"][..]
            } else {
                ty
            };
            self.output(binder, ty, owner, &format!("{name}.new"), &mut keys)
                .ok_or("unsupported mutable type or model")?;
        }
        if keys.is_empty() {
            return Err("no supported result or mutable parameter");
        }
        Ok(keys)
    }
}
