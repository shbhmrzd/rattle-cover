use rattle_cover::{analyze, Evidence, Review};
use serde::Serialize;
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::ExitCode,
};

const HELP: &str = "rattle-cover analyze [PATH] [--json] [--fail-on-gap]

Review explicit result fields in top-level .rt function contracts.
PATH defaults to the current directory. No compiler or network required.
Exit 1 with --fail-on-gap for unmentioned fields. Exit 2 for errors or no
supported functions. Unknowns are reported separately. This is not a proof.";

#[derive(Serialize)]
struct FileReport {
    path: PathBuf,
    #[serde(flatten)]
    review: Review,
}

#[derive(Default, Serialize)]
struct Summary {
    functions: usize,
    branches: usize,
    gaps: usize,
    unknown: usize,
    skipped: usize,
}

#[derive(Serialize)]
struct Report {
    schema_version: u8,
    summary: Summary,
    files: Vec<FileReport>,
}

fn list(path: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    let ty = fs::symlink_metadata(path)?.file_type();
    if ty.is_dir() {
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            if entry.file_name() != ".git" && entry.file_name() != "target" {
                list(&entry.path(), files)?;
            }
        }
    } else if ty.is_file() && path.extension().is_some_and(|e| e == "rt") {
        files.push(path.to_path_buf());
    }
    Ok(())
}

fn render(report: &Report) {
    for file in &report.files {
        for f in &file.review.functions {
            println!("{}:{}  {}", file.path.display(), f.line, f.name);
            for branch in &f.branches {
                println!("  {} (line {})", branch.condition, branch.line);
                for (field, status) in &branch.fields {
                    println!("    {field:<14} {}", status.label());
                }
            }
        }
        for reason in &file.review.skipped {
            println!("{}  skipped: {reason}", file.path.display());
        }
    }
    let s = &report.summary;
    println!(
        "Functions {} | Branches {} | Unmentioned {} | Unknown {} | Skipped {}",
        s.functions, s.branches, s.gaps, s.unknown, s.skipped
    );
    println!("Syntactic review only. No proof was checked.");
}

fn run() -> Result<u8, String> {
    let mut args = env::args().skip(1);
    let mut path = None;
    let mut json = false;
    let mut fail = false;
    match args.next().as_deref() {
        Some("analyze") => (),
        Some("--version" | "-V") => {
            println!("rattle-cover {}", env!("CARGO_PKG_VERSION"));
            return Ok(0);
        }
        Some("--help" | "-h") => {
            println!("{HELP}");
            return Ok(0);
        }
        _ => return Err(HELP.into()),
    }
    for arg in args {
        match arg.as_str() {
            "--json" => json = true,
            "--fail-on-gap" => fail = true,
            "--help" | "-h" => {
                println!("{HELP}");
                return Ok(0);
            }
            _ if !arg.starts_with('-') && path.is_none() => path = Some(PathBuf::from(arg)),
            _ => return Err(format!("unexpected argument {arg}\n{HELP}")),
        }
    }
    let mut paths = vec![];
    let root = path.unwrap_or_else(|| PathBuf::from("."));
    list(&root, &mut paths).map_err(|e| format!("{}: {e}", root.display()))?;
    if paths.is_empty() {
        return Err(format!("no .rt files in {}", root.display()));
    }
    paths.sort();
    let mut summary = Summary::default();
    let mut files = vec![];
    for path in paths {
        let source = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let review = analyze(&source).map_err(|e| format!("{}: {e}", path.display()))?;
        summary.functions += review.functions.len();
        summary.skipped += review.skipped.len();
        for f in &review.functions {
            summary.branches += f.branches.len();
            for b in &f.branches {
                for status in b.fields.values() {
                    match status {
                        Evidence::Unmentioned => summary.gaps += 1,
                        Evidence::Unknown => summary.unknown += 1,
                        _ => (),
                    }
                }
            }
        }
        files.push(FileReport { path, review });
    }
    let report = Report {
        schema_version: 1,
        summary,
        files,
    };
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
        );
    } else {
        render(&report);
    }
    if report.summary.functions == 0 {
        return Err("no supported functions found".into());
    }
    Ok(u8::from(fail && report.summary.gaps > 0))
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("rattle-cover: {e}");
            ExitCode::from(2)
        }
    }
}
