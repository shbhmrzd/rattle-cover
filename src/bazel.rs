//! Static subset of BUILD.bazel. Never load Starlark or look up a file outside
//! the supplied snapshot. Only explicit, local edges may connect two crates.
use crate::{next, shapes::parts};
use std::collections::{BTreeMap, BTreeSet};

type Files = BTreeMap<String, String>;
#[derive(Default)]
pub(crate) struct Dependencies {
    pub edges: BTreeMap<String, BTreeMap<String, String>>,
    pub lemmas: BTreeMap<String, String>,
    pub names: BTreeMap<String, String>,
}

struct Rule {
    name: String,
    deps: Vec<String>,
    binary: bool,
    logic: Option<String>,
}

// Split simple calls into identifiers, delimited strings and punctuation.
// Quoted delimiters and comments must not produce fake rules.
fn tokens(mut src: &str) -> Option<Vec<&str>> {
    let mut out = vec![];
    let mut close = vec![];
    while !src.is_empty() {
        src = src.trim_start();
        let Some(c) = src.chars().next() else {
            break;
        };
        let n = match c {
            '#' => {
                src = src.split_once('\n').map_or("", |(_, tail)| tail);
                continue;
            }
            '"' | '\'' => {
                let mut end = None;
                let mut chars = src.char_indices().skip(1);
                while let Some((at, ch)) = chars.next() {
                    match ch {
                        '\\' => {
                            chars.next()?;
                        }
                        '\n' => return None,
                        _ if ch == c => {
                            end = Some(at + 1);
                            break;
                        }
                        _ => (),
                    }
                }
                end?
            }
            ch if ch.is_alphanumeric() || ch == '_' => src
                .find(|x: char| !x.is_alphanumeric() && x != '_')
                .unwrap_or(src.len()),
            _ => {
                match c {
                    '(' => close.push(')'),
                    '{' => close.push('}'),
                    '[' => close.push(']'),
                    ')' | '}' | ']' if close.pop() != Some(c) => return None,
                    _ => (),
                }
                c.len_utf8()
            }
        };
        out.push(&src[..n]);
        src = &src[n..];
    }
    close.is_empty().then_some(out)
}

fn literal<'a>(w: &[&'a str]) -> Option<&'a str> {
    let [s] = w else { return None };
    (s.starts_with(['"', '\'']) && !s.contains('\\')).then(|| &s[1..s.len() - 1])
}

fn rule(source: &str) -> Option<Rule> {
    let words = tokens(source)?;
    let mut rule: Option<Rule> = None;
    let mut printing_test = false;
    let mut names = BTreeSet::new();
    let mut i = 0;
    while i < words.len() {
        let [callee, "(", ..] = &words[i..] else {
            return None;
        };
        let end = next(&words, i + 1);
        let args = &words[i + 2..end - 1];
        i = end;
        // The upstream test harness forwards its literal deps to a binary.
        // Do not recognize unrelated macros with the same short name.
        if *callee == "load" {
            let mut items = parts(args);
            let harness =
                items.next().and_then(literal) == Some("//compiler/test-harness:defs.bzl");
            for item in items {
                if item.starts_with(&["printing_test", "="]) {
                    return None;
                }
                if literal(item) == Some("printing_test") {
                    if !harness || printing_test {
                        return None;
                    }
                    printing_test = true;
                }
            }
            continue;
        }
        let binary = match *callee {
            "rattle_library" => false,
            "rattle_binary" => true,
            "printing_test" if printing_test => true,
            _ => continue,
        };
        let mut name = None;
        let mut deps = None;
        let mut logic = None;
        for arg in parts(args) {
            match arg {
                ["logic", "=", value @ ..] if logic.is_none() => {
                    logic = Some(literal(value).map(str::to_owned))
                }
                ["logic", ..] => logic = Some(None),
                ["name", "=", value @ ..] if name.is_none() => name = Some(literal(value)?),
                ["deps", "=", "[", labels @ .., "]"] if deps.is_none() => {
                    deps = Some(parts(labels).map(literal).collect::<Option<Vec<_>>>()?)
                }
                ["deps" | "name" | "srcs" | "crate_root", ..] => return None,
                [_, "=", ..] => (),
                _ => return None,
            }
        }
        let candidate = Rule {
            name: name?.to_owned(),
            deps: deps
                .unwrap_or_default()
                .into_iter()
                .map(str::to_owned)
                .collect(),
            binary,
            logic: logic.flatten(),
        };
        // Proof and execution targets can share src/main.rt. Only accept
        // variants if every binary has exactly the same literal edges.
        if !names.insert(candidate.name.clone()) {
            return None;
        }
        if let Some(previous) = &mut rule {
            if previous.logic != candidate.logic {
                previous.logic = None
            }
            if !previous.binary
                || !binary
                || previous.deps != candidate.deps
                || previous.name.split('.').next() != candidate.name.split('.').next()
            {
                return None;
            }
        } else {
            rule = Some(candidate);
        }
    }
    rule
}

fn label(s: &str) -> Option<(&str, &str)> {
    let raw = s.strip_prefix("//")?;
    let (pkg, name) = raw
        .split_once(':')
        .unwrap_or((raw, raw.rsplit('/').next()?));
    if pkg.split('/').any(|part| matches!(part, "" | "." | "..")) || name.is_empty() {
        return None;
    }
    Some((pkg, name))
}

fn workspace<'a>(files: &Files, dir: &'a str) -> &'a str {
    let mut prefix = dir;
    while !prefix.is_empty() {
        if files.contains_key(&format!("{prefix}MODULE.bazel")) {
            return prefix;
        }
        prefix = prefix[..prefix.len() - 1]
            .rsplit_once('/')
            .map_or("", |(p, _)| &prefix[..p.len() + 1]);
    }
    ""
}

// Follow a literal Rattle logic dependency to its declared library.
// Never use a similarly named directory or a library from another workspace.
fn lemmas(files: &Files, prefix: &str, logic: &str) -> Option<String> {
    let (package, target) = label(logic)?;
    let dir = format!("{prefix}{package}/");
    if workspace(files, &dir) != prefix {
        return None;
    }
    let w = tokens(files.get(&format!("{dir}BUILD.bazel"))?)?;
    let mut i = 0;
    let mut library = None;
    while i < w.len() {
        let [callee, "(", ..] = &w[i..] else {
            return None;
        };
        let end = next(&w, i + 1);
        let args = &w[i + 2..end - 1];
        i = end;
        if *callee != "rattle_logic"
            || !parts(args)
                .any(|a| matches!(a,["name","=",name @ ..] if literal(name)==Some(target)))
        {
            continue;
        }
        if library.is_some()
            || ["name", "libraries"]
                .iter()
                .any(|key| parts(args).filter(|arg| arg.first() == Some(key)).count() != 1)
        {
            return None;
        }
        let ["libraries", "=", "{", entries @ .., "}"] =
            parts(args).find(|a| a.first() == Some(&"libraries"))?
        else {
            return None;
        };
        for entry in parts(entries) {
            let [key, ":", value] = entry else {
                return None;
            };
            if literal(&[value])? == "RattleLemmas" {
                if library.is_some() {
                    return None;
                }
                let (pkg, name) = label(literal(&[key])?)?;
                let path = format!("{prefix}{pkg}/");
                if name != "lemmas"
                    || pkg.rsplit('/').next() != Some("lemmas")
                    || workspace(files, &path) != prefix
                {
                    return None;
                }
                library = Some(format!("{path}src/"));
            }
        }
        library.as_ref()?;
    }
    let path = library?;
    files
        .contains_key(&format!("{path}Lib.antt"))
        .then_some(path)
}

pub(crate) fn connections(files: &Files) -> Dependencies {
    let mut packages = BTreeMap::new();
    for (path, source) in files {
        let Some(dir) = path.strip_suffix("BUILD.bazel") else {
            continue;
        };
        if !dir.is_empty() && !dir.ends_with('/') {
            continue;
        }
        let Some(r) = rule(source) else { continue };
        let root = format!("{dir}src/{}.rt", if r.binary { "main" } else { "lib" });
        if files.contains_key(&root) {
            packages.insert(dir, (r, root, workspace(files, dir)));
        }
    }
    let mut deps = Dependencies::default();
    for (caller, root, prefix) in packages.values() {
        if let Some(lib) = caller
            .logic
            .as_deref()
            .and_then(|l| lemmas(files, prefix, l))
        {
            deps.lemmas.insert(root.clone(), lib);
        }
        deps.names.insert(
            root.clone(),
            caller.name.split('.').next().unwrap_or_default().to_owned(),
        );
        let mut seen = BTreeSet::new();
        for dep in &caller.deps {
            let Some((package, target)) = label(dep) else {
                continue;
            };
            let path = format!("{prefix}{package}/");
            let Some((r, other, scope)) = packages.get(path.as_str()) else {
                continue;
            };
            if r.binary || scope != prefix || r.name != target || root == other {
                continue;
            }
            let key = target.split('.').next().unwrap_or_default();
            let names = deps.edges.entry(root.clone()).or_default();
            if !seen.insert(key) {
                names.remove(key);
            } else {
                names.insert(key.to_owned(), other.clone());
            }
        }
    }
    deps
}
