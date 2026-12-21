//! Index declarations by their source module. No global fallback by short name.
use crate::{
    find_top, next, qualifiers,
    shapes::{angle_end, binder, parameters, parts, type_end},
    AbstractKind, Words,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Arc,
};

pub(crate) enum LibraryShape {
    Value,
    Unit,
}

pub(crate) enum Body<'a> {
    Record(Vec<(&'a str, Words<'a>)>),
    Tuple(Vec<Words<'a>>),
    Alias(Words<'a>),
    Enum(Words<'a>),
    Foreign,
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
    models: Vec<Implementation<'a>>,
    globs: Vec<Vec<&'a str>>,
}

impl Module<'_> {
    fn expand_import<'a>(&'a self, names: &[&'a str]) -> Option<Vec<&'a str>> {
        let (first, tail) = names.split_first()?;
        if self.ambiguous.contains(first)
            || self.defs.contains_key(first)
            || self.children.contains_key(first)
        {
            return None;
        }
        let mut full = self
            .imports
            .get(first)
            .cloned()
            .unwrap_or_else(|| vec![*first]);
        full.extend_from_slice(tail);
        Some(full)
    }
}

#[derive(Default)]
pub(crate) struct Index<'a> {
    pub helpers: BTreeMap<String, crate::helpers::Table>,
    modules: BTreeMap<String, Module<'a>>,
    pub(crate) dependencies: crate::bazel::Dependencies,
    pub(crate) predicates: crate::predicates::Catalog<'a>,
    parents: BTreeMap<String, Option<String>>,
    models: BTreeMap<(String, &'a str), Option<Model>>,
}

pub(crate) struct Model {
    pub kind: AbstractKind,
    pub definition: Arc<str>,
}

struct Implementation<'a> {
    marker: Words<'a>,
    target: Words<'a>,
    params: Words<'a>,
    body: Words<'a>,
    declaration: Words<'a>,
}

impl<'a> Implementation<'a> {
    fn marker(&self, module: &Module<'a>) -> Option<AbstractKind> {
        let names = module.expand_import(&path(self.marker)?)?;
        match names.as_slice() {
            ["Model"] | ["std" | "core", "marker", "Model"] => Some(AbstractKind::Model),
            ["Owns"] | ["std" | "core", "marker", "Owns"] => Some(AbstractKind::Owns),
            _ => None,
        }
    }

    fn read(&self, kind: AbstractKind, decl: &Decl, name: &str) -> Option<Model> {
        // Specializations cannot be applied to every instantiation.
        let mut vars = parts(self.params)
            .filter_map(|param| match param {
                ["const" | "level" | "'", var, ..] | [var, ..] => Some(*var),
                _ => None,
            })
            .collect::<BTreeSet<_>>();
        let pos = self
            .target
            .iter()
            .position(|s| *s == "<")
            .unwrap_or(self.target.len());
        let (args, _) = binder(self.target, pos)?;
        let args = parts(args).collect::<Vec<_>>();
        parameters(decl.params, &args)?;
        for arg in args {
            match arg {
                [var] | ["'", var] if vars.remove(*var) => (),
                _ => return None,
            }
        }
        // Do not silently fall back to storage fields for a partial model.
        let mut members = BTreeSet::new();
        let mut i = 0;
        while i < self.body.len() {
            if let ["ghost", member, "=", "{", first, ..] = &self.body[i..] {
                if *first != "}" && !members.insert(*member) {
                    return None;
                }
            }
            i = next(self.body, i);
        }
        let complete = match (kind, &decl.body) {
            (AbstractKind::Owns, _) => members.contains("decode") && members.contains("definition"),
            (AbstractKind::Model, Body::Enum(variants)) => {
                !variants.is_empty()
                    && parts(variants).all(|mut v| {
                        while v.starts_with(&["#", "["]) {
                            v = &v[next(v, 1)..];
                        }
                        v.first().is_some_and(|variant| members.contains(variant))
                    })
            }
            (AbstractKind::Model, _) => members.contains(name),
            _ => false,
        };
        (members.contains("Value") && complete).then(|| Model {
            kind,
            definition: self.declaration.join(" ").into(),
        })
    }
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
        full.pop();
        m.globs.push(full);
        return;
    }
    let key = alias.unwrap_or(last);
    if m.imports.insert(key, full).is_some() {
        m.ambiguous.insert(key);
    }
}

fn field_type<'a>(mut f: Words<'a>) -> Words<'a> {
    while f.starts_with(&["#", "["]) {
        f = &f[next(f, 1)..];
    }
    match f {
        ["pub", "(", "crate" | "super" | "self" | "in", ..] if next(f, 1) < f.len() => {
            &f[next(f, 1)..]
        }
        ["pub", rest @ ..] => rest,
        _ => f,
    }
}

fn record<'a>(w: Words<'a>) -> Body<'a> {
    let mut fields = vec![];
    for f in parts(w).map(field_type) {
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
        i = qualifiers(w, i);
    }
    let body = match *w.get(i)? {
        "{" if w[at] == "enum" => Body::Enum(&w[i + 1..next(w, i) - 1]),
        "(" => Body::Tuple(parts(&w[i + 1..next(w, i) - 1]).map(field_type).collect()),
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
    pub fn build(
        files: &BTreeMap<String, Words<'a>>,
        dependencies: crate::bazel::Dependencies,
    ) -> Self {
        let mut index = Self {
            dependencies,
            ..Self::default()
        };
        for (file, w) in files {
            index.scan(file, w, files, 0);
        }
        for (file, m) in &index.modules {
            for imp in &m.models {
                let Some(kind) = imp.marker(m) else { continue };
                let Some(names) = path(imp.target.split(|t| *t == "<").next().unwrap_or_default())
                else {
                    continue;
                };
                if let Some((module, name)) = index.resolve_type(file, &names) {
                    let Some(decl) = index.modules[&module].defs.get(name) else {
                        continue;
                    };
                    let model = imp.read(kind, decl, name);
                    // Multiple implementations require a compiler to disambiguate.
                    index
                        .models
                        .entry((module, name))
                        .and_modify(|slot| *slot = None)
                        .or_insert(model);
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
                ["extern", "\"Rust\"", "{", ..] => {
                    // Extern types have names but no visible storage layout.
                    // Only direct type declarations supply opaque values.
                    let end = next(w, i + 2);
                    let mut j = i + 3;
                    while j < end - 1 {
                        if let ["type", name, ";", ..] = &w[j..] {
                            let decl = Decl {
                                params: &[],
                                body: Body::Foreign,
                            };
                            if m.defs.insert(name, decl).is_some() {
                                m.ambiguous.insert(name);
                            }
                        }
                        j = next(w, j);
                    }
                    i = end;
                }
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
                    } else {
                        m.ambiguous.insert(name);
                    }
                    i = next(w, i + 2);
                }
                // Precise captures in `impl Trait + use<T>` are not imports.
                ["use", "<", ..] => i = angle_end(w, i + 1).unwrap_or(i + 1),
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
                    if let Some((params, start)) = binder(w, i + 1) {
                        let mut j = start;
                        while j < w.len() && !matches!(w[j], "{" | ";" | "for") {
                            j = if w[j] == "<" {
                                angle_end(w, j).unwrap_or(j + 1)
                            } else {
                                next(w, j)
                            };
                        }
                        if w.get(j) == Some(&"for") {
                            if let Some(end) = type_end(w, j + 1) {
                                let body = qualifiers(w, end);
                                if w.get(body) == Some(&"{") {
                                    let close = next(w, body);
                                    m.models.push(Implementation {
                                        marker: &w[start..j],
                                        target: &w[j + 1..end],
                                        params,
                                        body: &w[body + 1..close - 1],
                                        declaration: &w[i..close],
                                    });
                                    i = close;
                                    continue;
                                }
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

    pub(crate) fn root<'s>(&'s self, file: &'s str) -> Option<&'s str> {
        let mut root = file;
        let mut seen = BTreeSet::new();
        while let Some(parent) = self.parents.get(root) {
            if !seen.insert(root) {
                return None;
            }
            root = parent.as_deref()?;
        }
        Some(root)
    }

    pub fn in_crate(&self, file: &str) -> bool {
        self.root(file)
            .is_some_and(|root| matches!(root.rsplit('/').next(), Some("lib.rt" | "main.rt")))
    }

    fn resolve(
        &self,
        file: &str,
        names: &[&'a str],
        depth: usize,
        external: bool,
    ) -> Option<(String, &'a str)> {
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
            "crate" => self.root(file)?,
            _ => {
                // In `use compact::{compact, Numbers}` the function has
                // the same name as the module. It cannot qualify Numbers.
                if let Some(pre) = m
                    .imports
                    .get(key)
                    .filter(|p| tail.is_empty() || p.as_slice() != [key, key])
                {
                    if m.defs.contains_key(key) {
                        return None;
                    }
                    let mut expanded = pre.clone();
                    expanded.extend_from_slice(tail);
                    return self.resolve(file, &expanded, depth + 1, true);
                }
                if tail.is_empty() {
                    return Some((file.into(), key));
                }
                if let Some(local) = m.children.get(key) {
                    local
                } else {
                    // Only the leading name in a path may name a dependency.
                    // A named import starts its own path in its declaring crate.
                    if !external || m.defs.contains_key(key) {
                        return None;
                    }
                    self.dependencies.edges.get(self.root(file)?)?.get(key)?
                }
            }
        };
        self.resolve(scope, tail, depth + 1, false)
    }

    // A glob may contribute a directly declared type, or leave an
    // unshadowed prelude type alone. Every glob must be accounted for.
    // Never chase transitive globs or use a global short-name fallback.
    fn resolve_type(&self, file: &str, names: &[&'a str]) -> Option<(String, &'a str)> {
        let direct = self.resolve(file, names, 0, true)?;
        let [name] = names else { return Some(direct) };
        let local = &self.modules[file];
        if local.defs.contains_key(name) || local.imports.contains_key(name) {
            return Some(direct);
        }
        let mut found = None;
        for glob in &local.globs {
            if glob.is_empty() {
                return None;
            }
            // A known enum glob imports variants, not arbitrary types.
            if let Some((scope, key)) = self.resolve(file, glob, 0, true) {
                if let Some(Decl {
                    body: Body::Enum(variants),
                    ..
                }) = self.modules[&scope].defs.get(key)
                {
                    if variants.contains(name) {
                        return None;
                    }
                    continue;
                }
            }
            let mut path = glob.clone();
            path.push(name);
            let (scope, key) = self.resolve(file, &path, 0, true)?;
            let module = &self.modules[&scope];
            if module.defs.contains_key(key) {
                if found.is_some() {
                    return None;
                }
                found = Some((scope, key));
            } else if !module.globs.is_empty()
                || module.children.contains_key(key)
                || key != *name
                || module.imports.contains_key(key)
            {
                return None;
            }
        }
        Some(found.unwrap_or(direct))
    }

    // An inherent impl may appear in a sibling module of the type it extends.
    pub fn declared(&self, file: &str, ty: Words<'a>) -> bool {
        path(ty)
            .and_then(|names| self.resolve_type(file, &names))
            .is_some_and(|(scope, name)| self.local(&scope, name))
    }

    fn local(&self, file: &str, name: &str) -> bool {
        self.modules[file].defs.contains_key(name)
    }

    pub fn unresolved_import(&self, file: &str, ret: Words) -> Option<String> {
        let [name] = ret else { return None };
        let m = &self.modules[file];
        let path = m.imports.get(name)?;
        let first = *path.first()?;
        if matches!(first, "std" | "core" | "crate" | "self" | "super")
            || m.ambiguous.contains(name)
            || m.children.contains_key(first)
            || m.imports.contains_key(first)
            || self.local(file, name)
        {
            return None;
        }
        Some(path.join("::"))
    }

    pub fn model(&self, file: &str, name: &'a str) -> Option<&Model> {
        self.models
            .get(&(file.to_owned(), name))
            .and_then(Option::as_ref)
    }

    // Only known paths with the declared arity have a library model.
    // A local module or a renamed dependency called std must not qualify.
    pub fn standard_wrapper(
        &self,
        file: &str,
        names: &[&str],
        arity: usize,
    ) -> Option<LibraryShape> {
        let module = &self.modules[file];
        let full = module.expand_import(names)?;
        let root = *full.first()?;
        if module.children.contains_key(root)
            || module.defs.contains_key(root)
            || module.ambiguous.contains(root)
            || module.imports.contains_key(root)
        {
            return None;
        }
        match (full.as_slice(), arity) {
            // The Rattle Owns instances expose Unit, never the cell contents.
            (
                ["std" | "core", "sync", "atomic", "AtomicBool" | "AtomicU8" | "AtomicU16" | "AtomicU32" | "AtomicU64" | "AtomicUsize"
                | "AtomicI8" | "AtomicI16" | "AtomicI32" | "AtomicI64" | "AtomicIsize"],
                0,
            )
            | (["std" | "core", "sync", "atomic", "AtomicPtr" | "Atomic"], 1)
            | (["std" | "core", "cell", "Cell" | "OnceCell" | "RefCell"], 1) => {
                Some(LibraryShape::Unit)
            }
            (["std", "collections", "HashMap"], 2 | 3)
            | (["std", "collections", "HashSet"], 1 | 2)
            | (["std", "collections", "BTreeMap"], 2)
            | (["std", "collections", "BTreeSet" | "BinaryHeap" | "VecDeque"], 1)
            | (["std", "sync", "Mutex"], 1 | 2)
            | (["std", "sync", "Arc"], 1)
            | (["std" | "core", "ptr", "NonNull"], 1)
            | (["std", "rc", "Rc"], 1)
            | (["std" | "core", "cell", "UnsafeCell"], 1)
            | (["std" | "core", "fmt", "Result"], 0)
            | (["std" | "core", "fmt", "Formatter"], 0 | 1)
            | (["std" | "core", "object", "RefDyn"], 2) => Some(LibraryShape::Value),
            _ => None,
        }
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
        let (scope, name) = self.resolve_type(file, names)?;
        if matches!(self.models.get(&(scope.clone(), name)), Some(None)) {
            return None;
        }
        let m = self.modules.get(&scope)?;
        let decl = m.defs.get(name);
        if decl.is_none() && (names.len() != 1 || scope != file) {
            return None;
        }
        Some((scope, decl, name))
    }
}
