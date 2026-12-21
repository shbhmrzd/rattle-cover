//! Resolve a type where it was declared, and its type arguments where they
//! were supplied. This matters when two modules use the same short name.
use super::{
    modules::{Body, Index, LibraryShape},
    next, AbstractKind, Words,
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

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

pub(crate) fn type_end(w: Words, i: usize) -> Option<usize> {
    type_end_at(w, i, 0)
}

// Parse paths and the bounds of an opaque type without consuming the next
// clause. A callable's arrow belongs to the bound, not to the outer function.
fn type_end_at(w: Words, mut i: usize, depth: usize) -> Option<usize> {
    if depth > 32 {
        return None;
    }
    while w.get(i) == Some(&"&") {
        i += 1;
        if w.get(i) == Some(&"'") {
            i += 2;
        }
        if w.get(i) == Some(&"mut") {
            i += 1;
        }
    }
    if matches!(w.get(i), Some(&"impl" | &"dyn")) {
        i += 1;
        loop {
            if w.get(i) == Some(&"'") {
                w.get(i + 1)?;
                i += 2;
            } else {
                let name = w.get(i)?;
                if !name.starts_with(|c: char| c.is_alphabetic() || c == '_')
                    || matches!(
                        *name,
                        "where" | "ensures" | "requires" | "spec" | "impl" | "dyn"
                    )
                {
                    return None;
                }
                i = type_end_at(w, i, depth + 1)?;
                if w.get(i) == Some(&"(") {
                    i = next(w, i);
                    if w.get(i) == Some(&"->") {
                        i = type_end_at(w, i + 1, depth + 1)?;
                    }
                }
            }
            if w.get(i) != Some(&"+") {
                return Some(i);
            }
            i += 1;
        }
    }
    if matches!(
        *w.get(i)?,
        "{" | ";" | "where" | "ensures" | "requires" | "spec"
    ) {
        return None;
    }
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

pub(crate) fn primitive(t: &str) -> bool {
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

// Lifetimes can be omitted as a group. A trailing proof level may be
// implicit too. Neither has storage, but a missing type or const must still
// fail rather than shifting a type argument into another parameter's slot.
pub(crate) fn parameters<'a>(params: Words<'a>, actual: &[Words]) -> Option<Vec<Words<'a>>> {
    let mut formals = parts(params).peekable();
    if actual.first().is_none_or(|arg| arg.first() != Some(&"'")) {
        while formals.next_if(|p| p.first() == Some(&"'")).is_some() {}
    }
    let mut matched = Vec::new();
    for arg in actual {
        let formal = formals.next()?;
        if arg.is_empty() || (formal.first() == Some(&"'")) != (arg.first() == Some(&"'")) {
            return None;
        }
        matched.push(formal);
    }
    formals
        .all(|p| p.first() == Some(&"level"))
        .then_some(matched)
}

#[derive(Default)]
pub(crate) struct Outputs {
    pub keys: Vec<String>,
    pub whole: BTreeSet<String>,
    pub abstract_outputs: BTreeMap<String, AbstractKind>,
    pub definitions: BTreeMap<String, Arc<str>>,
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
    pub fn abstract_leaf(&mut self, prefix: &str, kind: AbstractKind) -> Option<()> {
        self.abstract_outputs.insert(prefix.into(), kind);
        self.leaf(prefix, true)
    }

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
                if fields.len() == 1 && items.last() != Some(&",") && next(ty, 0) == ty.len() {
                    return self.expand(index, ctx, items, prefix, depth + 1);
                }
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
                    // A loan nested in final state has two endpoints too.
                    // The outer .new selects the state of the argument. The
                    // inner .old and .new belong to the loan stored there.
                    self.expand(index, ctx, value, &format!("{prefix}.old"), depth + 1)?;
                    return self.expand(index, ctx, value, &format!("{prefix}.new"), depth + 1);
                }
                return self.expand(index, ctx, inner, &format!("{prefix}.now"), depth + 1);
            }
            [kind @ ("impl" | "dyn"), ..] if type_end(ty, 0) == Some(ty.len()) => {
                return self.abstract_leaf(
                    prefix,
                    if *kind == "impl" {
                        AbstractKind::ImplTrait
                    } else {
                        AbstractKind::DynTrait
                    },
                );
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
        let actual = parts(args).collect::<Vec<_>>();
        if let Some(shape) = index.standard_wrapper(ctx.file, &names, actual.len()) {
            return match shape {
                LibraryShape::Value => self.abstract_leaf(prefix, AbstractKind::Library),
                LibraryShape::Unit => Some(()),
            };
        }
        let (file, decl, name) = index.lookup(ctx.file, &names)?;
        let Some(decl) = decl else {
            return match (name, actual.len()) {
                ("PhantomData", 1) => Some(()),
                ("Vec" | "Option" | "Box" | "MaybeNan", 1)
                | ("Result", 1 | 2)
                | ("String" | "str", 0) => self.leaf(prefix, true),
                _ => None,
            };
        };
        let formals = parameters(decl.params, &actual)?;
        if let Some(model) = index.model(&file, name) {
            self.definitions
                .insert(prefix.into(), model.definition.clone());
            return self.abstract_leaf(prefix, model.kind);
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
            Body::Enum(_) => self.leaf(prefix, true),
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
            Body::Foreign => self.abstract_leaf(prefix, AbstractKind::Foreign),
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
        Ok(out)
    }
}
