//! File and Git inputs. Git comparisons read committed blob bytes. No checkout,
//! temporary worktree, text conversion or diff driver is needed.
use rattle_cover::{analyze, diff::Diff, Review};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

pub fn files(path: &Path) -> io::Result<Vec<PathBuf>> {
    let mut paths = vec![];
    let mut todo = vec![path.to_owned()];
    while let Some(path) = todo.pop() {
        let kind = fs::symlink_metadata(&path)?.file_type();
        if kind.is_dir() {
            for entry in fs::read_dir(&path)? {
                let e = entry?;
                if e.file_name() != ".git" && e.file_name() != "target" {
                    todo.push(e.path());
                }
            }
        } else if kind.is_file() && path.extension().is_some_and(|ext| ext == "rt") {
            paths.push(path);
        }
    }
    paths.sort();
    Ok(paths)
}

pub fn read(path: &Path) -> Result<Review, String> {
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

fn tree(rev: &str) -> Result<Tree, String> {
    let commit = git(&[
        "rev-parse",
        "--verify",
        "--end-of-options",
        &format!("{rev}^{{commit}}"),
    ])?;
    let items = git(&["ls-tree", "--full-tree", "-rz", commit.trim()])?;
    let mut map = Tree::new();
    for entry in items.split_terminator('\0') {
        let (meta, path) = entry.split_once('\t').ok_or("malformed ls-tree record")?;
        if !path.ends_with(".rt") || path.split('/').any(|c| c == "target" || c == ".git") {
            continue;
        }
        let mut parts = meta.split_ascii_whitespace();
        if !matches!(parts.next(), Some("100644" | "100755")) {
            continue;
        }
        if parts.next() != Some("blob") {
            continue;
        }
        map.insert(
            path.to_owned(),
            parts.next().ok_or("missing object id")?.to_owned(),
        );
    }
    Ok(map)
}

fn local(root: &Path) -> Result<Tree, String> {
    let mut map = Tree::new();
    for path in files(root).map_err(|e| format!("{}: {e}", root.display()))? {
        let relative = path.strip_prefix(root).map_err(|e| e.to_string())?;
        let name = relative.to_str().ok_or("file name is not UTF-8")?;
        map.insert(
            name.into(),
            path.to_str().ok_or("path is not UTF-8")?.into(),
        );
    }
    Ok(map)
}

fn load(value: Option<&String>, from_git: bool) -> Result<Review, String> {
    match value {
        None => analyze(""),
        Some(oid) if from_git => analyze(&git(&["cat-file", "blob", oid])?),
        Some(path) => read(Path::new(path)),
    }
}

pub fn compare(before: &str, after: &str, from_git: bool) -> Result<Diff, String> {
    let (a, b) = if from_git {
        (tree(before)?, tree(after)?)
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
            let mut diff = Diff::default();
            diff.compare(after, &read(a)?, &read(b)?)?;
            return Ok(diff);
        }
        (local(a)?, local(b)?)
    };
    if !from_git && a.is_empty() && b.is_empty() {
        return Err("no .rt files to compare".into());
    }
    let mut diff = Diff::default();
    for path in a.keys().chain(b.keys()).collect::<BTreeSet<_>>() {
        if from_git && a.get(path) == b.get(path) {
            continue;
        }
        let old = load(a.get(path), from_git).map_err(|e| format!("{before} {path}: {e}"))?;
        let new = load(b.get(path), from_git).map_err(|e| format!("{after} {path}: {e}"))?;
        diff.compare(path, &old, &new)
            .map_err(|e| format!("{path}: {e}"))?;
    }
    Ok(diff)
}
