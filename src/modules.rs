//! Index declarations by their source module. No global fallback by short name.
use crate::{
    find_top, next,
    shapes::{angle_end, binder, parts, type_end},
    Words,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

pub(crate) enum Body<'a> {
    Record(Vec<(&'a str, Words<'a>)>),
    Tuple(Vec<Words<'a>>),
    Alias(Words<'a>),
    Enum,
    Unsupported,
}

pub(crate) struct Decl<'a> {
    pub params: Words<'a>,
    pub body: Body<'a>,
}

#[derive(Default)]
struct Module<'a> {
    defs: BTreeMap<&'a str, Decl<'a>>,
    imports: BTreeMap<&'a str, Vec<&'a str>>,
    ambiguous: BTreeSet<&'a str>,
    children: BTreeMap<&'a str, String>,
    models: Vec<Words<'a>>,
    wildcard: bool,
}

#[derive(Default)]
pub(crate) struct Index<'a> {
    modules: BTreeMap<String, Module<'a>>,
    parents: BTreeMap<String, Option<String>>,
    opaque: BTreeSet<(String, String)>,
}

fn path<'a>(w: Words<'a>) -> Option<Vec<&'a str>> {
    let mut names = vec![];
    let mut rest = w;
    while let Some((&name, tail)) = rest.split_first() {
        names.push(name);
        if tail.is_empty() {
            break;
        }
        rest = tail.strip_prefix(&[":", ":"])?;
    }
    Some(names)
}

fn import<'a>(m: &mut Module<'a>, prefix: &[&'a str], w: Words<'a>, depth: usize) {
    if w.is_empty() || depth > 32 {
        return;
    }
    if let Some(at) = find_top(w, "{") {
        let Some(group) = path(&w[..at]) else {
            return;
        };
        let mut pre = prefix.to_vec();
        pre.extend(group);
        for item in parts(&w[at + 1..next(w, at) - 1]) {
            import(m, &pre, item, depth + 1);
        }
        return;
    }
    let (w, alias) = match w {
        [p @ .., "as", name] => (p, Some(*name)),
        _ => (w, None),
    };
    let Some(names) = path(w) else {
        return;
    };
    let mut full = prefix.to_vec();
    if names != ["self"] {
        full.extend(names);
    }
    let Some(&last) = full.last() else {
        return;
    };
    if last == "*" {
        m.wildcard = true;
        return;
    }
    let key = alias.unwrap_or(last);
    if m.imports.insert(key, full).is_some() {
        m.ambiguous.insert(key);
    }
}

fn record<'a>(w: Words<'a>) -> Body<'a> {
    let mut fields = vec![];
    for mut f in parts(w) {
        while f.starts_with(&["#", "["]) {
            f = &f[next(f, 1)..];
        }
        if let Some(rest) = f.strip_prefix(&["pub"]) {
            f = if rest.first() == Some(&"(") {
                &rest[next(rest, 0)..]
            } else {
                rest
            };
        }
        if f.first() == Some(&"ghost") {
            continue;
        }
        let [name, ":", ty @ ..] = f else {
            return Body::Unsupported;
        };
        fields.push((*name, ty));
    }
    Body::Record(fields)
}

fn declaration<'a>(w: Words<'a>, at: usize) -> Option<(Decl<'a>, usize)> {
    let (params, mut i) = binder(w, at + 2)?;
    if w[at] == "type" {
        if w.get(i) != Some(&"=") {
            return None;
        }
        let end = i + find_top(&w[i..], ";")?;
        return Some((
            Decl {
                params,
                body: Body::Alias(&w[i + 1..end]),
            },
            end + 1,
        ));
    }
    if w.get(i) == Some(&"where") || w.get(i) == Some(&"logic") {
        i += find_top(&w[i..], "{")?;
    }
    let body = match *w.get(i)? {
        "{" if w[at] == "enum" => Body::Enum,
        "(" => Body::Tuple(
            parts(&w[i + 1..next(w, i) - 1])
                .map(|part| part.strip_prefix(&["pub"]).unwrap_or(part))
                .collect(),
        ),
        "{" => record(&w[i + 1..next(w, i) - 1]),
        _ => Body::Unsupported,
    };
    Some((Decl { params, body }, next(w, i)))
}

fn children(file: &str, name: &str) -> [String; 2] {
    let file = Path::new(file);
    let mut dir = file.parent().unwrap_or(Path::new("")).to_path_buf();
    if !matches!(
        file.file_stem().and_then(|s| s.to_str()),
        Some("lib" | "main" | "mod")
    ) {
        if let Some(stem) = file.file_stem() {
            dir.push(stem);
        }
    }
    [
        dir.join(format!("{name}.rt")),
        dir.join(name).join("mod.rt"),
    ]
    .map(|p| p.to_string_lossy().replace(std::path::MAIN_SEPARATOR, "/"))
}

impl<'a> Index<'a> {
    pub fn build(files: &BTreeMap<String, Words<'a>>) -> Self {
        let mut index = Self::default();
        for (file, w) in files {
            index.scan(file, w, files, 0);
        }
        for (file, m) in &index.modules {
            for ty in &m.models {
                let Some(names) =
                    path(&ty[..ty.iter().position(|t| *t == "<").unwrap_or(ty.len())])
                else {
                    continue;
                };
                if let Some((module, name)) = index.resolve(file, &names, 0) {
                    index.opaque.insert((module, name.to_string()));
                }
            }
        }
        index
    }

    fn scan(
        &mut self,
        file: &str,
        w: Words<'a>,
        files: &BTreeMap<String, Words<'a>>,
        depth: usize,
    ) {
        if depth > 32 {
            return;
        }
        let mut m = Module::default();
        let mut i = 0;
        while i < w.len() {
            match &w[i..] {
                ["mod", name, delim @ (";" | "{"), ..] => {
                    let child = if *delim == "{" {
                        let id = format!("{file}::{name}");
                        self.scan(&id, &w[i + 3..next(w, i + 2) - 1], files, depth + 1);
                        Some(id)
                    } else {
                        let mut candidates = children(file, name)
                            .into_iter()
                            .filter(|p| p != file && files.contains_key(p));
                        let first = candidates.next();
                        first.filter(|_| candidates.next().is_none())
                    };
                    if let Some(id) = child {
                        self.parents
                            .entry(id.clone())
                            .and_modify(|p| *p = None)
                            .or_insert(Some(file.into()));
                        if m.children.insert(name, id).is_some() {
                            m.ambiguous.insert(name);
                        }
                    }
                    i = next(w, i + 2);
                }
                ["use", ..] => {
                    if let Some(end) = find_top(&w[i..], ";") {
                        import(&mut m, &[], &w[i + 1..i + end], 0);
                        i += end + 1;
                    } else {
                        i += 1;
                    }
                }
                ["struct" | "type" | "enum", name, ..] => {
                    if let Some((d, end)) = declaration(w, i) {
                        if m.defs.insert(name, d).is_some() {
                            m.ambiguous.insert(name);
                        }
                        i = end;
                    } else {
                        i += 1;
                    }
                }
                ["impl", ..] => {
                    if let Some((_, mut j)) = binder(w, i + 1) {
                        while j < w.len() && !matches!(w[j], "{" | ";" | "for") {
                            j = if w[j] == "<" {
                                angle_end(w, j).unwrap_or(j + 1)
                            } else {
                                next(w, j)
                            };
                        }
                        if w.get(j) == Some(&"for")
                            && w[i..j].iter().any(|s| matches!(*s, "Model" | "Owns"))
                        {
                            if let Some(end) = type_end(w, j + 1) {
                                m.models.push(&w[j + 1..end]);
                            }
                        }
                    }
                    i += 1;
                }
                _ => i = next(w, i),
            }
        }
        self.modules.insert(file.into(), m);
    }

    fn resolve(&self, file: &str, names: &[&'a str], depth: usize) -> Option<(String, &'a str)> {
        if depth > 32 {
            return None;
        }
        let (&key, tail) = names.split_first()?;
        let m = self.modules.get(file)?;
        if m.ambiguous.contains(key) {
            return None;
        }
        let scope = match key {
            "self" => file,
            "super" => self.parents.get(file)?.as_deref()?,
            "crate" => {
                let mut root = file;
                let mut seen = BTreeSet::new();
                while let Some(parent) = self.parents.get(root) {
                    if !seen.insert(root) {
                        return None;
                    }
                    root = parent.as_deref()?;
                }
                root
            }
            _ => {
                if let Some(pre) = m.imports.get(key) {
                    if m.defs.contains_key(key) {
                        return None;
                    }
                    let mut expanded = pre.clone();
                    expanded.extend_from_slice(tail);
                    return self.resolve(file, &expanded, depth + 1);
                }
                if tail.is_empty() {
                    return Some((file.into(), key));
                }
                m.children.get(key)?
            }
        };
        self.resolve(scope, tail, depth + 1)
    }

    // An inherent impl may appear in a sibling module of the type it extends.
    pub fn declared(&self, file: &str, ty: Words<'a>) -> bool {
        path(ty)
            .and_then(|names| self.resolve(file, &names, 0))
            .is_some_and(|(scope, name)| self.local(&scope, name))
    }

    fn local(&self, file: &str, name: &str) -> bool {
        self.modules[file].defs.contains_key(name)
    }

    pub fn lookup(
        &self,
        file: &str,
        names: &[&'a str],
    ) -> Option<(String, Option<&Decl<'a>>, &'a str)> {
        // Only recognize standard-library collections on explicit standard
        // paths or unshadowed prelude names. Never guess an external layout.
        if matches!(names.first(), Some(&"core" | &"std"))
            && !self.modules[file].children.contains_key(names[0])
        {
            return Some((file.into(), None, *names.last()?));
        }
        if let [name] = names {
            if let Some(pre) = self.modules[file].imports.get(name) {
                if matches!(pre.first(), Some(&"core" | &"std"))
                    && !self.modules[file].ambiguous.contains(name)
                    && !self.local(file, name)
                {
                    return Some((file.into(), None, *pre.last()?));
                }
            }
        }
        let (scope, name) = self.resolve(file, names, 0)?;
        if self.opaque.contains(&(scope.clone(), name.to_owned())) {
            return None;
        }
        let m = self.modules.get(&scope)?;
        let decl = m.defs.get(name);
        if decl.is_none() && (names.len() != 1 || m.wildcard || scope != file) {
            return None;
        }
        Some((scope, decl, name))
    }
}
