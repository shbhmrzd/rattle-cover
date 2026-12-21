mod compare;
mod inputs;
mod inventory;
use rattle_cover::{
    review::{Signal, Status},
    triage::{Gap, Tier},
    Evidence, Review,
};
use serde::Serialize;
use std::{env, path::PathBuf, process::ExitCode};

const HELP: &str =
    "rattle-cover analyze [PATH] [--bazel] [--specs] [--json | --gaps-only] [--triage]
    [--fail-on-gap | --fail-on-priority]
rattle-cover diff [--git] BEFORE AFTER [--bazel] [--specs] [--json | --markdown] [--fail-on POLICY]
rattle-cover survey [PATH | --git REV] [--bazel] [--specs [--omissions]] [--json [--signatures]]
Use survey --specs --omissions to find candidate contract changes.
Run rattle-cover diff --help for comparison policies.

Review return values and mutable state in .rt contracts.
--bazel resolves local dependencies from literal BUILD.bazel rules.
--specs reads local AnTT helpers and predicates under the supplied directory.
PATH defaults to the current directory. No compiler or network required.
--triage ranks gaps and explains review cases. Add --json to see every row.
--fail-on-priority enables triage and exits 1 for priority gaps only.
--fail-on-gap checks all unmentioned fields. Exit 2 for errors or no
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
struct Report<'a> {
    schema_version: u8,
    summary: Summary,
    files: &'a [FileReport],
    #[serde(skip_serializing_if = "Option::is_none")]
    triage: Option<Triage<'a>>,
}

#[derive(Serialize)]
struct RankedGap<'a> {
    path: &'a std::path::Path,
    function: &'a str,
    declaration_line: usize,
    #[serde(flatten)]
    gap: Gap<'a>,
}

#[derive(Default, Serialize)]
struct ReviewSummary {
    candidate: usize,
    explained: usize,
    open: usize,
}

#[derive(Default, Serialize)]
struct Triage<'a> {
    priority: usize,
    review: usize,
    backlog: usize,
    review_summary: ReviewSummary,
    findings: Vec<RankedGap<'a>>,
}

fn rank(files: &[FileReport]) -> Triage<'_> {
    let mut t = Triage::default();
    for file in files {
        for function in &file.review.functions {
            for gap in function.triage() {
                match gap.tier {
                    Tier::Priority => t.priority += 1,
                    Tier::Review => t.review += 1,
                    Tier::Backlog => t.backlog += 1,
                }
                if let Some(a) = gap.assessment {
                    match a.status {
                        Status::Candidate => t.review_summary.candidate += 1,
                        Status::Explained => t.review_summary.explained += 1,
                        Status::Open => t.review_summary.open += 1,
                    }
                }
                t.findings.push(RankedGap {
                    path: &file.path,
                    function: &function.name,
                    declaration_line: function.line,
                    gap,
                });
            }
        }
    }
    t.findings.sort_by_key(|r| r.gap.tier);
    t
}

fn render_triage(t: &Triage, s: &Summary) {
    let noun = if s.gaps == 1 { "gap" } else { "gaps" };
    println!(
        "{} raw {noun} | Priority {} | Review {} | Backlog {}",
        s.gaps, t.priority, t.review, t.backlog
    );
    if t.review != 0 {
        let r = &t.review_summary;
        println!(
            "Review cases | Candidate {} | Explained {} | Open {}",
            r.candidate, r.explained, r.open
        );
    }
    let mut context = 0;
    for row in &t.findings {
        let g = &row.gap;
        // A missing result field can be constructed in the return
        // expression without any assignment. Keep those rows visible.
        if g.field
            .split_once(".new.")
            .is_some_and(|(root, _)| !matches!(root, "result" | "io"))
            && g.assessment.is_some_and(|a| {
                matches!(a.signal, Signal::SharedProjection | Signal::NoLocalWrite)
            })
        {
            context += 1;
            continue;
        }
        if g.tier == Tier::Backlog {
            continue;
        }
        println!(
            "\n[{}] {}:{}  {}  {}",
            g.tier.label(),
            row.path.display(),
            g.line,
            row.function,
            g.condition
        );
        print!("  {} · {}", g.field, g.reason.explanation());
        if let Some(line) = g.write_line {
            print!(" (assignment at line {line})");
        }
        println!();
        if let Some(a) = g.assessment {
            let label = match a.status {
                Status::Candidate => "Candidate",
                Status::Explained => "Explained",
                Status::Open => "Open",
            };
            print!("  {label}");
            if let Some(line) = a.source_line {
                print!(" (line {line})");
            }
            println!(" · {}", a.signal.explanation());
        }
        if let Some(clause) = &g.suggestion {
            println!("  If required by callers, consider `{clause}`");
        }
    }
    if context != 0 {
        println!(
            "Predicate omissions without a direct write grouped here: {context}. See --triage --json for every row."
        );
    }
    if t.backlog != 0 {
        println!(
            "\n{} backlog gaps have no explicit postcondition or direct write signal. \
             See --triage --json for all rows.",
            t.backlog
        );
    }
    println!(
        "Functions {} | Unknown {} | Skipped {}",
        s.functions, s.unknown, s.skipped
    );
    println!("Review suggestions only. No proof was checked.");
}

fn render(report: &Report, gaps_only: bool) {
    for file in report.files {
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
            for pred in &f.predicates {
                println!("  {} ({} line {})", pred.name, pred.path, pred.line);
            }
            if let Some(helper) = &f.spec_helper {
                println!(
                    "  specs.{} (specs/Lib.antt, line {})",
                    helper.name, helper.line
                );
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
                    if let Some(guards) = branch.conditions.get(field) {
                        for guard in guards {
                            println!("      when {guard}");
                        }
                    }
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
    let mut triage = false;
    let mut fail_priority = false;
    let mut gaps_only = false;
    let mut scope = inputs::Scope::default();
    match args.next().as_deref() {
        Some("analyze") => (),
        Some("diff") => return compare::run(args),
        Some("survey") => return inventory::run(args),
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
            "--bazel" => scope.bazel = true,
            "--specs" => scope.specs = true,
            "--json" => json = true,
            "--gaps-only" => gaps_only = true,
            "--fail-on-gap" => fail = true,
            "--triage" => triage = true,
            "--fail-on-priority" => {
                triage = true;
                fail_priority = true;
            }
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
    if triage && gaps_only {
        return Err("choose either --triage or --gaps-only".into());
    }
    if fail && fail_priority {
        return Err("choose either --fail-on-gap or --fail-on-priority".into());
    }
    let root = path.unwrap_or_else(|| PathBuf::from("."));
    let paths = inputs::scan(&root, scope)?;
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
        files: &files,
        triage: triage.then(|| rank(&files)),
    };
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
        );
    } else if let Some(t) = &report.triage {
        render_triage(t, &report.summary);
    } else {
        render(&report, gaps_only);
    }
    if report.summary.functions == 0 {
        return Err("no supported functions found".into());
    }
    let priority = report.triage.is_some_and(|t| t.priority > 0);
    Ok(u8::from(
        (fail && report.summary.gaps > 0) || (fail_priority && priority),
    ))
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
