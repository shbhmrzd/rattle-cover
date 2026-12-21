//! Command-line contract comparison and rendering.
use crate::inputs;
use rattle_cover::{
    diff::{Diff, Finding},
    Evidence,
};
use serde::Serialize;

const HELP: &str =
    "rattle-cover diff BEFORE AFTER [--bazel] [--specs] [--json | --markdown] [--fail-on never|regression|review]
rattle-cover diff --git BASE HEAD [same options]

Compare two .rt files, two directories, or two local commits. Git mode reads
changed files from the entire repository. With --bazel, compare whole
workspaces and resolve local BUILD.bazel dependencies. With --specs, read
local AnTT helpers and predicates. Use a merge base for a pull request.
The default only reports changes. 'review' also gates uncertain changes and
removed outcomes. Exit 1 when the gate triggers, 2 for errors. No proofs run.";

#[derive(Serialize)]
struct Report<'a> {
    schema_version: u8,
    mode: &'static str,
    before: &'a str,
    after: &'a str,
    #[serde(flatten)]
    changes: Diff,
}

fn clean(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

fn cell(s: &str) -> String {
    // A report can contain a path supplied by a pull request.
    let mut out = String::new();
    for c in clean(s).chars().take(280) {
        if c.is_alphanumeric() || matches!(c, ' ' | '.' | '/' | ':' | '-' | '≡' | '→') {
            out.push(c);
        } else {
            out.push_str(&format!("&#{};", c as u32));
        }
    }
    out
}

fn location(f: &Finding) -> String {
    match (f.old_line, f.new_line) {
        (_, Some(line)) => format!("{}:{line}", clean(&f.path)),
        (Some(line), None) => format!("{}:{line} (before)", clean(&f.path)),
        _ => clean(&f.path),
    }
}

fn label(e: Option<Evidence>) -> &'static str {
    e.map_or("absent", Evidence::label)
}

fn details(f: &Finding) -> String {
    match &f.field {
        Some(field) => format!(
            "{} ({} → {}) · {}",
            clean(field),
            label(f.before),
            label(f.after),
            f.reason
        ),
        None => f.reason.into(),
    }
}

fn render(diff: &Diff, markdown: bool) {
    let s = &diff.summary;
    if markdown {
        println!("## Rattle contract review\n");
    }
    println!(
        "Regressions {} · Review {} · Improvements {}",
        s.regressions, s.review, s.improvements
    );
    println!(
        "\nFiles compared {} · Functions {} → {} · Skipped {} → {}",
        s.files_compared, s.functions_before, s.functions_after, s.skipped_before, s.skipped_after
    );
    if s.files_compared == 0 {
        println!("\nNo changed .rt files.");
    } else if s.functions_before + s.functions_after == 0 {
        println!("\nNo supported functions in the compared files.");
    } else if diff.findings.is_empty() {
        println!("\nNo changes detected in supported contracts.");
    }
    if markdown && !diff.findings.is_empty() {
        println!(
            "\n| Level | Source | Function | Outcome | Finding |\n| --- | --- | --- | --- | --- |"
        );
    }
    for (i, f) in diff.findings.iter().enumerate() {
        let condition = f.condition.as_deref().unwrap_or("—");
        if markdown {
            if i == 100 {
                println!(
                    "\n{} more findings. Use JSON for the full report.",
                    diff.findings.len() - i
                );
                break;
            }
            println!(
                "| {} | {} | {} | {} | {} |",
                f.level.label(),
                cell(&location(f)),
                cell(&f.function),
                cell(condition),
                cell(&details(f))
            );
        } else {
            println!(
                "\n[{}] {}  {}  {}\n  {}",
                f.level.label(),
                location(f),
                clean(&f.function),
                clean(condition),
                details(f)
            );
        }
    }
    println!("\nSyntactic evidence only. Skipped functions are outside the comparison.");
}

pub fn run(mut args: impl Iterator<Item = String>) -> Result<u8, String> {
    let mut git = false;
    let mut scope = inputs::Scope::default();
    let mut json = false;
    let mut markdown = false;
    let mut policy = "never".to_string();
    let mut paths = vec![];
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                println!("{HELP}");
                return Ok(0);
            }
            "--git" => git = true,
            "--bazel" => scope.bazel = true,
            "--specs" => scope.specs = true,
            "--json" => json = true,
            "--markdown" => markdown = true,
            "--fail-on" => policy = args.next().ok_or("missing --fail-on policy")?,
            _ if arg.starts_with('-') => return Err(format!("unexpected option {arg}\n{HELP}")),
            _ => paths.push(arg),
        }
    }
    let [before, after] = paths.as_slice() else {
        return Err(HELP.into());
    };
    if json && markdown {
        return Err("choose only one output format".into());
    }
    if !matches!(policy.as_str(), "never" | "regression" | "review") {
        return Err(HELP.into());
    }
    let mut changes = inputs::compare(before, after, git, scope)?;
    changes.findings.sort_by_key(|f| f.level);
    let s = &changes.summary;
    let empty = s.files_compared != 0 && s.functions_before + s.functions_after == 0;
    let fail = policy != "never" && (s.regressions > 0 || (policy == "review" && s.review > 0));
    if json {
        let report = Report {
            schema_version: 1,
            mode: if git { "git" } else { "paths" },
            before,
            after,
            changes,
        };
        println!(
            "{}",
            serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
        );
    } else {
        render(&changes, markdown);
    }
    if empty {
        return Err("no supported functions on either side".into());
    }
    Ok(u8::from(fail))
}
