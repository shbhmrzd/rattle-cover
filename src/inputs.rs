//! File and Git inputs. Git comparisons read committed blob bytes. No checkout,
//! temporary worktree, text conversion or diff driver is needed.
use rattle_cover::{analyze, analyze_files, diff::Diff, Review};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Clone, Copy, Default)]
pub struct Scope {
    pub bazel: bool,
    pub specs: bool,
}

impl Scope {
    fn includes(self, path: &Path) -> bool {
        path.extension().is_some_and(|ext| ext == "rt")
            || self.bazel && metadata(path)
            || self.specs
                && path.extension().is_some_and(|ext| ext == "antt")
                && (path.ancestors().any(|dir| dir.ends_with("specs"))
                    || self.bazel
                        && ["Lib.antt", "Results.antt", "Options.antt"]
                            .iter()
                            .any(|file| path.ends_with(Path::new("lemmas/src").join(file))))
    }
}

fn metadata(path: &Path) -> bool {
    matches!(
        path.file_name().and_then(|s| s.to_str()),
        Some("BUILD.bazel" | "MODULE.bazel")
    )
}

// Symlink contents are path text only. Never open a source through a link.
fn files(path: &Path, scope: Scope, survey: bool, links: &mut Tree) -> io::Result<Vec<PathBuf>> {
    let root = path;
    let mut paths = vec![];
    let mut todo = vec![path.to_owned()];
    while let Some(path) = todo.pop() {
        let kind = fs::symlink_metadata(&path)?.file_type();
        if kind.is_dir() {
            for entry in fs::read_dir(&path)? {
                let e = entry?;
                if e.file_name() != ".git" && (survey || e.file_name() != "target") {
                    todo.push(e.path());
                }
            }
        } else if kind.is_symlink() && path.extension().is_some_and(|ext| ext == "rt") {
            if survey || scope.bazel {
                let relative = path.strip_prefix(root).unwrap_or(&path);
                let name = relative.to_str().ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidData, "link name is not UTF-8")
                })?;
                let dest = if scope.bazel {
                    fs::read_link(&path)?
                        .to_str()
                        .unwrap_or("")
                        .replace(std::path::MAIN_SEPARATOR, "/")
                } else {
                    String::new()
                };
                links.insert(name.replace(std::path::MAIN_SEPARATOR, "/"), dest);
            }
        } else if kind.is_file() && scope.includes(&path) {
            paths.push(path);
        }
    }
    paths.sort();
    Ok(paths)
}

// For a direct file next to the crate entry point, load sibling modules
// for context. Only the requested file appears in the report.
fn read(path: &Path) -> Result<Review, String> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    if ["lib.rt", "main.rt"]
        .iter()
        .any(|name| fs::symlink_metadata(parent.join(name)).is_ok_and(|m| m.is_file()))
    {
        let key = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("invalid filename")?;
        return snapshot(&local(parent, Scope::default(), false)?, false, false)?
            .remove(key)
            .ok_or_else(|| format!("missing source: {}", path.display()));
    }
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    analyze(&text).map_err(|e| format!("{}: {e}", path.display()))
}

fn git(args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .args(args)
        .output()
        .map_err(|e| format!("git: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "git {}: {}",
            args[0],
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    String::from_utf8(output.stdout).map_err(|_| format!("git {} returned non-UTF-8 data", args[0]))
}

type Tree = BTreeMap<String, String>;

#[derive(Default, PartialEq)]
struct Snapshot {
    files: Tree,
    links: Tree,
}

fn tree(rev: &str, scope: Scope, survey: bool) -> Result<Snapshot, String> {
    let commit = git(&[
        "rev-parse",
        "--verify",
        "--end-of-options",
        &format!("{rev}^{{commit}}"),
    ])?;
    let items = git(&["ls-tree", "--full-tree", "-rz", commit.trim()])?;
    let mut map = Snapshot::default();
    for entry in items.split_terminator('\0') {
        let (meta, path) = entry.split_once('\t').ok_or("malformed ls-tree record")?;
        if !scope.includes(Path::new(path))
            || path
                .split('/')
                .any(|c| (!survey && c == "target") || c == ".git")
        {
            continue;
        }
        let mut parts = meta.split_ascii_whitespace();
        let mode = parts.next();
        let output = match mode {
            Some("120000") if (survey || scope.bazel) && path.ends_with(".rt") => &mut map.links,
            Some("100644" | "100755") => &mut map.files,
            _ => continue,
        };
        if parts.next() != Some("blob") {
            continue;
        }
        output.insert(
            path.to_owned(),
            parts.next().ok_or("missing object id")?.to_owned(),
        );
    }
    Ok(map)
}

fn local(root: &Path, scope: Scope, survey: bool) -> Result<Snapshot, String> {
    let mut map = Snapshot::default();
    for path in files(root, scope, survey, &mut map.links)
        .map_err(|e| format!("{}: {e}", root.display()))?
    {
        let relative = path.strip_prefix(root).map_err(|e| e.to_string())?;
        let name = relative
            .to_str()
            .ok_or("file name is not UTF-8")?
            .replace(std::path::MAIN_SEPARATOR, "/");
        map.files
            .insert(name, path.to_str().ok_or("path is not UTF-8")?.into());
    }
    Ok(map)
}

fn batch(paths: &[(&String, &String)], out: &mut Tree) -> Result<(), String> {
    let mut child = Command::new("git")
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    // The caller bounds each input batch to 32 object IDs.
    let mut pipe = child.stdin.take().ok_or("missing Git input")?;
    for (_, id) in paths {
        writeln!(pipe, "{id}").map_err(|e| e.to_string())?;
    }
    drop(pipe);
    let data = child.wait_with_output().map_err(|e| e.to_string())?;
    if !data.status.success() {
        return Err("could not read Git objects".into());
    }
    let mut bytes = data.stdout.as_slice();
    for &(path, id) in paths {
        let end = bytes
            .iter()
            .position(|b| *b == b'\n')
            .ok_or("missing Git blob")?;
        let header = std::str::from_utf8(&bytes[..end]).map_err(|e| e.to_string())?;
        let size = header
            .strip_prefix(&format!("{id} blob "))
            .and_then(|n| n.parse::<usize>().ok())
            .ok_or("invalid Git blob header")?;
        bytes = &bytes[end + 1..];
        if bytes.get(size) != Some(&b'\n') {
            return Err("incomplete Git blob".into());
        }
        let text =
            std::str::from_utf8(&bytes[..size]).map_err(|_| format!("{path} is not UTF-8"))?;
        out.insert(path.clone(), text.to_owned());
        bytes = &bytes[size + 1..];
    }
    Ok(())
}

fn read_sources(tree: &Tree, git_mode: bool) -> Result<Tree, String> {
    let mut src = Tree::new();
    if git_mode {
        for paths in tree.iter().collect::<Vec<_>>().chunks(32) {
            batch(paths, &mut src)?;
        }
    } else {
        for (key, path) in tree {
            src.insert(
                key.clone(),
                fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?,
            );
        }
    }
    Ok(src)
}

pub fn inventory(
    root: &str,
    git_mode: bool,
    scope: Scope,
    signatures: bool,
    omissions: bool,
) -> Result<(rattle_cover::survey::Survey, Vec<String>), String> {
    let (src, aliases, links) = inventory_sources(root, git_mode, scope)?;
    let report =
        rattle_cover::survey::survey_detailed(&src, scope.bazel, &aliases, signatures, omissions)?;
    Ok((report, links))
}

// The comparison harness uses exactly the same regular files and aliases
// as the survey. Neither path follows a filesystem link.
pub fn inventory_sources(
    root: &str,
    git_mode: bool,
    scope: Scope,
) -> Result<(Tree, Tree, Vec<String>), String> {
    let tree = if git_mode {
        tree(root, scope, true)?
    } else {
        let path = Path::new(root);
        if !fs::symlink_metadata(path).is_ok_and(|m| m.is_dir()) {
            return Err("survey requires a directory or --git REV".into());
        }
        local(path, scope, true)?
    };
    let src = read_sources(&tree.files, git_mode)?;
    let aliases = tree.aliases(git_mode, scope.bazel)?;
    Ok((src, aliases, tree.links.into_keys().collect()))
}

// Accept only one relative hop to an already selected regular source.
// Restrict .. to the leading sequence so we never collapse a directory
// symlink or a missing intermediate component into an unrelated path.
fn destination(link: &str, text: &str) -> Option<String> {
    if !text.ends_with(".rt") || Path::new(text).is_absolute() {
        return None;
    }
    let mut parts: Vec<_> = link.split('/').collect();
    parts.pop();
    let mut descending = false;
    for item in text.split('/') {
        match item {
            "" => return None,
            "." => (),
            ".." if descending => return None,
            ".." => {
                parts.pop()?;
            }
            name => {
                descending = true;
                parts.push(name);
            }
        }
    }
    Some(parts.join("/"))
}

impl Snapshot {
    fn aliases(&self, git_mode: bool, bazel: bool) -> Result<Tree, String> {
        if !bazel {
            return Ok(Tree::new());
        }
        let blobs;
        let links = if git_mode {
            blobs = read_sources(&self.links, true)?;
            &blobs
        } else {
            &self.links
        };
        Ok(links
            .iter()
            .filter_map(|(path, text)| {
                let dest = destination(path, text)?;
                self.files.contains_key(&dest).then(|| (path.clone(), dest))
            })
            .collect())
    }
}

fn snapshot(
    tree: &Snapshot,
    git_mode: bool,
    bazel: bool,
) -> Result<BTreeMap<String, Review>, String> {
    let src = read_sources(&tree.files, git_mode)?;
    if bazel {
        rattle_cover::analyze_bazel_with_aliases(&src, &tree.aliases(git_mode, bazel)?)
    } else {
        analyze_files(&src)
    }
}

pub fn scan(root: &Path, scope: Scope) -> Result<BTreeMap<String, Review>, String> {
    if fs::symlink_metadata(root).is_ok_and(|m| m.is_file())
        && root.extension().is_some_and(|e| e == "rt")
    {
        if scope.specs {
            return Err("--specs requires a crate or workspace directory".into());
        }
        if scope.bazel {
            return Err("--bazel requires a workspace directory".into());
        }
        return Ok(BTreeMap::from([(
            root.to_string_lossy().into_owned(),
            read(root)?,
        )]));
    }
    let tree = local(root, scope, false)?;
    let reviews = snapshot(&tree, false, scope.bazel)?;
    Ok(reviews
        .into_iter()
        .map(|(rel, r)| (tree.files[&rel].clone(), r))
        .collect())
}

// A type-only edit can change a contract in an unchanged file. Load the
// enclosing crate on both sides, then compare only changed files or reports.
fn affected(a: &Tree, b: &Tree) -> BTreeSet<String> {
    let all: BTreeSet<_> = a.keys().chain(b.keys()).collect();
    let mut roots = BTreeSet::new();
    for path in &all {
        if a.get(*path) == b.get(*path) {
            continue;
        }
        for dir in Path::new(path).ancestors().skip(1) {
            let root = dir.to_string_lossy().replace('\\', "/");
            let prefix = if root.is_empty() {
                String::new()
            } else {
                format!("{root}/")
            };
            if ["lib.rt", "main.rt"]
                .iter()
                .any(|n| all.contains(&format!("{prefix}{n}")))
            {
                roots.insert(dir.to_path_buf());
                break;
            }
        }
    }
    all.into_iter()
        .filter(|p| a.get(*p) != b.get(*p) || Path::new(p).ancestors().any(|d| roots.contains(d)))
        .cloned()
        .collect()
}

pub fn compare(before: &str, after: &str, from_git: bool, scope: Scope) -> Result<Diff, String> {
    let (mut a, mut b) = if from_git {
        (tree(before, scope, false)?, tree(after, scope, false)?)
    } else {
        let (a, b) = (Path::new(before), Path::new(after));
        for path in [a, b] {
            let ty = fs::symlink_metadata(path)
                .map_err(|e| format!("{}: {e}", path.display()))?
                .file_type();
            if !(ty.is_dir() || (ty.is_file() && path.extension().is_some_and(|e| e == "rt"))) {
                return Err(format!(
                    "expected a directory or regular .rt file: {}",
                    path.display()
                ));
            }
        }
        if a.is_dir() != b.is_dir() {
            return Err("compare two files or two directories".into());
        }
        if a.is_file() {
            if scope.specs {
                return Err("--specs requires two directories or Git revisions".into());
            }
            if scope.bazel {
                return Err("--bazel requires two workspace directories or Git revisions".into());
            }
            let mut diff = Diff::default();
            diff.compare(after, &read(a)?, &read(b)?)?;
            return Ok(diff);
        }
        (local(a, scope, false)?, local(b, scope, false)?)
    };
    if !from_git && a.files.is_empty() && b.files.is_empty() {
        return Err("no .rt files to compare".into());
    }
    // A build or spec edit can affect an unchanged source file. Compare
    // both full snapshots in these opt-in modes.
    if from_git && a == b {
        return Ok(Diff::default());
    }
    if from_git && !scope.bazel && !scope.specs {
        let paths = affected(&a.files, &b.files);
        a.files.retain(|p, _| paths.contains(p));
        b.files.retain(|p, _| paths.contains(p));
    }
    let old = snapshot(&a, from_git, scope.bazel).map_err(|e| format!("{before}: {e}"))?;
    let new = snapshot(&b, from_git, scope.bazel).map_err(|e| format!("{after}: {e}"))?;
    let mut diff = Diff::default();
    let empty = analyze("")?;
    if !from_git && old.is_empty() && new.is_empty() {
        return Err("no .rt files to compare".into());
    }
    for path in old.keys().chain(new.keys()).collect::<BTreeSet<_>>() {
        let left = old.get(path).unwrap_or(&empty);
        let right = new.get(path).unwrap_or(&empty);
        if from_git && a.files.get(path) == b.files.get(path) && left == right {
            continue;
        }
        diff.compare(path, left, right)
            .map_err(|e| format!("{path}: {e}"))?;
    }
    Ok(diff)
}
