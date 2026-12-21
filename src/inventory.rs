use crate::inputs::{self, Scope};
use rattle_cover::survey::{Counts, File};
use serde::Serialize;
use std::collections::BTreeMap;

const HELP: &str =
    "rattle-cover survey [PATH | --git REV] [--bazel] [--specs] [--json [--signatures]]
Count .rt sources, signatures and field evidence, including target directories.
Use --signatures with --json to list analyzed declarations and field counts.
Report symlinks without following them. Continue past individual syntax errors.
Exit 0 on a complete inventory, 1 for a partial report and 2 for input errors.";

#[derive(Serialize)]
struct Report {
    schema_version: u8,
    mode: &'static str,
    input: String,
    bazel: bool,
    specs: bool,
    source_paths: usize,
    regular_files: usize,
    scanned_files: usize,
    files_with_functions: usize,
    counts: Counts,
    skip_reasons: BTreeMap<String, usize>,
    errors: BTreeMap<String, String>,
    symlinks: Vec<String>,
    files: BTreeMap<String, File>,
}

pub fn run(args: impl Iterator<Item = String>) -> Result<u8, String> {
    let mut scope = Scope::default();
    let mut json = false;
    let mut signatures = false;
    let mut git = false;
    let mut root = None;
    for arg in args {
        match arg.as_str() {
            "--git" => git = true,
            "--bazel" => scope.bazel = true,
            "--specs" => scope.specs = true,
            "--json" => json = true,
            "--signatures" => signatures = true,
            "-h" | "--help" => {
                println!("{HELP}");
                return Ok(0);
            }
            _ if !arg.starts_with('-') && root.is_none() => root = Some(arg),
            _ => return Err(format!("unexpected argument {arg}\n{HELP}")),
        }
    }
    let input = match root {
        Some(v) => v,
        None if git => return Err("--git requires a revision".into()),
        None => ".".into(),
    };
    if signatures && !json {
        return Err("--signatures requires --json".into());
    }
    let (survey, symlinks) = inputs::inventory(&input, git, scope, signatures)?;
    let regular_files = survey.files.len() + survey.errors.len();
    if regular_files == 0 {
        return Err("no regular .rt files to survey".into());
    }
    let mut counts = Counts::default();
    let mut skip_reasons = BTreeMap::new();
    let mut files_with_functions = 0;
    for file in survey.files.values() {
        counts.add(&file.counts);
        files_with_functions += usize::from(file.counts.analyzed > 0);
        for reason in &file.skipped {
            let reason = reason.split_once(": ").map_or(reason.as_str(), |(_, r)| r);
            let key = if reason.starts_with("unresolved imported result type ") {
                "unresolved imported result type"
            } else {
                reason
            };
            *skip_reasons.entry(key.to_owned()).or_default() += 1;
        }
    }
    let report = Report {
        schema_version: 1,
        mode: if git { "git" } else { "directory" },
        input,
        bazel: scope.bazel,
        specs: scope.specs,
        source_paths: regular_files + symlinks.len(),
        regular_files,
        scanned_files: survey.files.len(),
        files_with_functions,
        counts,
        skip_reasons,
        errors: survey.errors,
        symlinks,
        files: survey.files,
    };
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
        );
    } else {
        render(&report);
    }
    Ok(u8::from(!report.errors.is_empty()))
}

fn render(r: &Report) {
    let c = &r.counts;
    println!(
        "{} .rt paths | {} regular files | {} symlinks skipped",
        r.source_paths,
        r.regular_files,
        r.symlinks.len()
    );
    println!(
        "{} files scanned | {} with analyzed functions | {} errors",
        r.scanned_files,
        r.files_with_functions,
        r.errors.len()
    );
    println!(
        "{} named fn tokens | {} outside the signature scan",
        c.named_fn_tokens, c.outside_scope
    );
    let seen = c.analyzed + c.skipped;
    let rate = if seen == 0 {
        "n/a".to_owned()
    } else {
        format!("{:.1}%", 100.0 * c.analyzed as f64 / seen as f64)
    };
    println!(
        "{} of {seen} encountered signatures analyzed ({rate}) | {} skipped ({} without supported outputs)",
        c.analyzed, c.skipped, c.no_output
    );
    println!(
        "{} analyzed functions with postconditions | {} fully referenced | {} only unknowns",
        c.with_postcondition, c.fully_referenced, c.unknown_only
    );
    println!(
        "{} field/outcome pairs | {} referenced | {} conditional | {} unmentioned | {} unknown",
        c.field_outcomes, c.referenced, c.conditional, c.unmentioned, c.unknown
    );
    println!(
        "{} unmentioned without a postcondition | {} unknown on mutable state or IO",
        c.unmentioned_without_postcondition, c.unknown_state
    );
    for (reason, n) in &r.skip_reasons {
        println!("  {n:>6}  {reason}");
    }
    for (path, error) in &r.errors {
        println!("[error] {path}  {error}");
    }
    println!("Syntactic inventory only. A reference does not prove a guarantee.");
}
