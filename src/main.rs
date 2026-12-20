mod compare;
mod inputs;
use rattle_cover::{Evidence, Review};
use serde::Serialize;
use std::{env, path::PathBuf, process::ExitCode};

const HELP: &str = "rattle-cover analyze [PATH] [--bazel] [--json | --gaps-only] [--fail-on-gap]
rattle-cover diff [--git] BEFORE AFTER [--bazel] [--json | --markdown] [--fail-on POLICY]
Run rattle-cover diff --help for comparison policies.

Review return values and mutable state in .rt contracts.
--bazel resolves local dependencies from literal BUILD.bazel rules.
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
    whole_value_outputs: usize,
    abstract_outputs: usize,
    spec_functions: usize,
    unknown_only_functions: usize,
}

#[derive(Serialize)]
struct Report {
    schema_version: u8,
    summary: Summary,
    files: Vec<FileReport>,
}

fn render(report: &Report, gaps_only: bool) {
    for file in &report.files {
        for f in &file.review.functions {
            if gaps_only {
                for b in &f.branches {
                    for (k, v) in &b.fields {
                        if *v == Evidence::Unmentioned {
                            println!(
                                "{}:{}  {}  {}  {} unmentioned{}",
                                file.path.display(),
                                b.line,
                                f.name,
                                b.condition,
                                k,
                                match f.abstract_outputs.get(k) {
                                    Some(kind) => format!(" ({} only)", kind.label()),
                                    None if f.whole_values.contains(k) => " (whole value)".into(),
                                    None => String::new(),
                                }
                            );
                        }
                    }
                }
                continue;
            }
            println!("{}:{}  {}", file.path.display(), f.line, f.name);
            if !f.specs.is_empty() {
                println!("  Spec: {}", f.specs.join(", "));
            }
            for member in &f.trait_members {
                println!("  Returned trait member: {member}");
            }
            if !f.whole_values.is_empty() {
                println!(
                    "  Whole values only: {}",
                    f.whole_values
                        .iter()
                        .map(|k| match f.abstract_outputs.get(k) {
                            Some(kind) => format!("{k} ({})", kind.label()),
                            None => k.clone(),
                        })
                        .collect::<Vec<_>>()
                        .join(", ")
                );
            }
            for branch in &f.branches {
                println!("  {} (line {})", branch.condition, branch.line);
                for (field, status) in &branch.fields {
                    println!("    {field:<14} {}", status.label());
                }
            }
        }
        if gaps_only {
            continue;
        }
        for reason in &file.review.skipped {
            println!("{}  skipped: {reason}", file.path.display());
        }
    }
    let s = &report.summary;
    println!(
        "Functions {} | Branches {} | Unmentioned {} | Unknown {} | Skipped {} | Whole values {}",
        s.functions, s.branches, s.gaps, s.unknown, s.skipped, s.whole_value_outputs
    );
    if s.abstract_outputs + s.spec_functions + s.unknown_only_functions > 0 {
        println!(
            "Abstract outputs {} | Functions with spec {} | Functions with only unknowns {}",
            s.abstract_outputs, s.spec_functions, s.unknown_only_functions
        );
    }
    println!("Syntactic review only. No proof was checked.");
}

fn run() -> Result<u8, String> {
    let mut args = env::args().skip(1);
    let mut path = None;
    let mut json = false;
    let mut fail = false;
    let mut gaps_only = false;
    let mut bazel = false;
    match args.next().as_deref() {
        Some("analyze") => (),
        Some("diff") => return compare::run(args),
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
            "--bazel" => bazel = true,
            "--json" => json = true,
            "--gaps-only" => gaps_only = true,
            "--fail-on-gap" => fail = true,
            "--help" | "-h" => {
                println!("{HELP}");
                return Ok(0);
            }
            _ if !arg.starts_with('-') && path.is_none() => path = Some(PathBuf::from(arg)),
            _ => return Err(format!("unexpected argument {arg}\n{HELP}")),
        }
    }
    if gaps_only && json {
        return Err("choose either --gaps-only or --json".into());
    }
    let root = path.unwrap_or_else(|| PathBuf::from("."));
    let paths = inputs::scan(&root, bazel)?;
    if paths.is_empty() {
        return Err(format!("no .rt files in {}", root.display()));
    }

    let mut summary = Summary::default();
    let mut files = vec![];
    for (path, review) in paths {
        let path = PathBuf::from(path);
        summary.functions += review.functions.len();
        summary.skipped += review.skipped.len();
        for f in &review.functions {
            summary.branches += f.branches.len();
            summary.whole_value_outputs += f.whole_values.len();
            summary.abstract_outputs += f.abstract_outputs.len();
            summary.spec_functions += usize::from(!f.specs.is_empty());
            summary.unknown_only_functions += usize::from(
                f.branches
                    .iter()
                    .flat_map(|b| b.fields.values())
                    .all(|v| *v == Evidence::Unknown),
            );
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
        schema_version: 2,
        summary,
        files,
    };
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
        );
    } else {
        render(&report, gaps_only);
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
