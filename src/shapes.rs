//! Resolve a type where it was declared, and its type arguments where they
//! were supplied. This matters when two modules use the same short name.
use super::{
    modules::{Body, Index},
    next, Words,
};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn angle_end(w: Words, start: usize) -> Option<usize> {
    let mut i = start;
    let mut depth = 0usize;
    while i < w.len() {
        match w[i] {
            "<" => depth += 1,
            ">" => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(i + 1);
                }
            }
            ";" => return None,
            _ => (),
        }
        i = next(w, i);
    }
    None
}

pub(crate) fn binder<'a>(w: Words<'a>, start: usize) -> Option<(Words<'a>, usize)> {
    if w.get(start) != Some(&"<") {
        return Some((&[], start));
    }
    let end = angle_end(w, start)?;
    Some((&w[start + 1..end - 1], end))
}

pub(crate) fn parts<'a>(mut w: Words<'a>) -> impl Iterator<Item = Words<'a>> {
    std::iter::from_fn(move || {
        if w.is_empty() {
            return None;
        }
        let mut end = 0;
        while end < w.len() && w[end] != "," {
            end = if w[end] == "<" {
                angle_end(w, end).unwrap_or(w.len())
            } else {
                next(w, end)
            };
        }
        let item = &w[..end];
        w = w.get(end + 1..).unwrap_or_default();
        Some(item)
    })
}

fn unborrow<'a>(w: Words<'a>) -> Words<'a> {
    match w {
        ["'", _, rest @ ..] => rest,
        _ => w,
    }
}

pub(crate) fn type_end(w: Words, mut i: usize) -> Option<usize> {
    while w.get(i) == Some(&"&") {
        i += 1;
        if w.get(i) == Some(&"'") {
            i += 2;
        }
        if w.get(i) == Some(&"mut") {
            i += 1;
        }
    }
    w.get(i)?;
    i = next(w, i);
    loop {
        if w.get(i) == Some(&"<") {
            i = angle_end(w, i)?;
        }
        if !w[i..].starts_with(&[":", ":"]) {
            return Some(i);
        }
        w.get(i + 2)?;
        i += 3;
    }
}

fn primitive(t: &str) -> bool {
    matches!(
        t,
        "bool"
            | "char"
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
            | "f32"
            | "f64"
    )
}

pub(crate) fn type_params<'a>(binder: Words<'a>) -> impl Iterator<Item = &'a str> {
    parts(binder).filter_map(|p| match p {
        ["'" | "const" | "level", ..] => None,
        [name, ..] => Some(*name),
        _ => None,
    })
}

#[derive(Default)]
pub(crate) struct Outputs {
    pub keys: Vec<String>,
    pub whole: BTreeSet<String>,
    visits: usize,
}

struct Context<'a, 's> {
    file: &'s str,
    self_ty: Option<Words<'a>>,
    free: BTreeSet<&'a str>,
    // Evaluate substitutions lazily. Phantom parameters don't require an
    // expansion and nested instantiations cannot capture a caller's binder.
    args: BTreeMap<&'a str, (&'s Context<'a, 's>, Words<'a>)>,
}

impl Outputs {
    fn leaf(&mut self, prefix: &str, whole: bool) -> Option<()> {
        if self.keys.len() >= 4096 {
            return None;
        }
        self.keys.push(prefix.into());
        if whole {
            self.whole.insert(prefix.into());
        }
        Some(())
    }

    fn expand<'a>(
        &mut self,
        index: &Index<'a>,
        ctx: &Context<'a, '_>,
        ty: Words<'a>,
        prefix: &str,
        depth: usize,
    ) -> Option<()> {
        self.visits += 1;
        if depth > 32 || self.visits > 16384 || prefix.len() > 8192 {
            return None;
        }
        match ty {
            ["(", ")"] => return Some(()),
            ["(", items @ .., ")"] => {
                let fields = parts(items).collect::<Vec<_>>();
                if !(2..=12).contains(&fields.len()) {
                    return None;
                }
                for (i, part) in fields.into_iter().enumerate() {
                    self.expand(index, ctx, part, &format!("{prefix}.{i}"), depth + 1)?;
                }
                return Some(());
            }
            ["[", .., "]"] => return self.leaf(prefix, true),
            ["&", inner @ ..] => {
                let inner = unborrow(inner);
                if let Some(value) = inner.strip_prefix(&["mut"]) {
                    // Returned loans have two endpoints in Rattle contracts.
                    // Keep both visible so the lend and write-back facts
                    // cannot mask one another.
                    if !prefix.starts_with("result") {
                        return None;
                    }
                    self.expand(index, ctx, value, &format!("{prefix}.old"), depth + 1)?;
                    return self.expand(index, ctx, value, &format!("{prefix}.new"), depth + 1);
                }
                return self.expand(index, ctx, inner, &format!("{prefix}.now"), depth + 1);
            }
            ["Self"] => return self.expand(index, ctx, ctx.self_ty?, prefix, depth + 1),
            [n] if primitive(n) => return self.leaf(prefix, false),
            [n] if ctx.free.contains(n) => return self.leaf(prefix, true),
            [n] if ctx.args.contains_key(n) => {
                let (caller, actual) = ctx.args[n];
                return self.expand(index, caller, actual, prefix, depth + 1);
            }
            _ => (),
        }
        let mut names = vec![*ty.first()?];
        let mut at = 1;
        while ty[at..].starts_with(&[":", ":"]) {
            names.push(*ty.get(at + 2)?);
            at += 3;
        }
        let (args, end) = binder(ty, at)?;
        if end != ty.len() {
            return None;
        }
        if names.len() > 1 && (ctx.free.contains(names[0]) || ctx.args.contains_key(names[0])) {
            return self.leaf(prefix, true);
        }
        let (file, decl, name) = index.lookup(ctx.file, &names)?;
        let actual = parts(args).collect::<Vec<_>>();
        let Some(decl) = decl else {
            return match (name, actual.len()) {
                ("PhantomData", 1) => Some(()),
                ("Vec" | "Option" | "Box" | "MaybeNan", 1)
                | ("Result", 1 | 2)
                | ("String" | "str", 0) => self.leaf(prefix, true),
                _ => None,
            };
        };
        let formals = parts(decl.params).collect::<Vec<_>>();
        if formals.len() != actual.len() {
            return None;
        }
        let mut child = Context {
            file: &file,
            self_ty: None,
            free: BTreeSet::new(),
            args: BTreeMap::new(),
        };
        for (formal, arg) in formals.into_iter().zip(actual) {
            if let Some(var) = type_params(formal).next() {
                child.args.insert(var, (ctx, arg));
            }
        }
        match &decl.body {
            Body::Enum => self.leaf(prefix, true),
            Body::Alias(target) => self.expand(index, &child, target, prefix, depth + 1),
            Body::Tuple(fields) => {
                for (i, ty) in fields.iter().enumerate() {
                    self.expand(index, &child, ty, &format!("{prefix}.field-{i}"), depth + 1)?;
                }
                Some(())
            }
            Body::Record(fields) => {
                for (field, ty) in fields {
                    self.expand(index, &child, ty, &format!("{prefix}.{field}"), depth + 1)?;
                }
                Some(())
            }
            Body::Unsupported => None,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Owner<'a> {
    pub ty: Words<'a>,
    pub params: Words<'a>,
}

impl<'a> Owner<'a> {
    pub fn path(self) -> Words<'a> {
        self.ty.split(|t| *t == "<").next().unwrap_or_default()
    }
}

impl<'a> Index<'a> {
    pub fn outputs(
        &self,
        file: &str,
        params: Words<'a>,
        ret: Words<'a>,
        owner: Option<Owner<'a>>,
        generics: Words<'a>,
    ) -> Result<Outputs, &'static str> {
        let mut free = type_params(generics).collect::<BTreeSet<_>>();
        if let Some(o) = owner {
            free.extend(type_params(o.params));
        }
        let ctx = Context {
            file,
            self_ty: owner.map(|o| o.ty),
            free,
            args: BTreeMap::new(),
        };
        let mut out = Outputs::default();
        let mut output = |ty: Words<'a>, prefix: &str| out.expand(self, &ctx, ty, prefix, 0);
        if !matches!(ret, [] | ["(", ")"]) {
            output(ret, "result").ok_or("unsupported result type or model")?;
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
            let ["mut", ty @ ..] = unborrow(ref_ty) else {
                continue;
            };
            let ty = if name == "self" && ty == ["self"] {
                &["Self"][..]
            } else {
                ty
            };
            output(ty, &format!("{name}.new")).ok_or("unsupported mutable type or model")?;
        }
        if out.keys.is_empty() {
            return Err("no supported result or mutable parameter");
        }
        Ok(out)
    }
}
