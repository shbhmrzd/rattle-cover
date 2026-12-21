use std::{
    env, fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Sandbox(PathBuf);
impl Sandbox {
    fn create() -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        let dir = env::temp_dir().join(format!(
            "rattle-cover-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn git(&self, args: &[&str]) {
        let o = Command::new("git")
            .current_dir(&self.0)
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=/dev/null",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    }
    fn run(&self, args: &[&str], code: i32) -> Output {
        let o = Command::new(env!("CARGO_BIN_EXE_rattle-cover"))
            .current_dir(&self.0)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(o.status.code(), Some(code), "{o:?}");
        o
    }
    fn write(&self, name: &str, s: &str) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, s).unwrap();
    }
}
impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
const GOOD: &str = include_str!("../examples/booking_fixed.rt");
const WEAK: &str = include_str!("../examples/booking.rt");

#[test]
fn git_compare_reads_only_committed_changes() {
    let repo = Sandbox::create();
    repo.git(&["init", "-q"]);
    repo.write("space in path/a.rt", GOOD);
    repo.write("unchanged.rt", WEAK);
    repo.git(&["add", "."]);
    repo.git(&["commit", "-qm", "baseline"]);
    repo.write("space in path/a.rt", WEAK);
    repo.git(&["commit", "-qam", "omit owner"]);
    repo.write("space in path/a.rt", "local unsaved work");
    let o = repo.run(
        &[
            "diff",
            "--git",
            "HEAD^",
            "HEAD",
            "--json",
            "--fail-on",
            "regression",
        ],
        1,
    );
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["summary"]["files_compared"], 1);
    assert_eq!(v["summary"]["regressions"], 1);
    assert_eq!(v["findings"][0]["path"], "space in path/a.rt");
    assert_eq!(v["findings"][0]["field"], "result.1");
    assert_eq!(
        fs::read_to_string(repo.0.join("space in path/a.rt")).unwrap(),
        "local unsaved work"
    );
    repo.run(&["diff", "--git", "HEAD", "HEAD", "--fail-on", "review"], 0);
    repo.run(&["diff", "--git", "unknown-ref", "HEAD"], 2);
}

#[test]
fn directory_matching_and_severity_gates() {
    let s = Sandbox::create();
    s.write("a/src/lib.rt", GOOD);
    s.write("b/src/lib.rt", WEAK);
    s.write("a/other/debt.rt", WEAK);
    s.write("b/other/debt.rt", WEAK);
    s.write("b/target/ignored.rt", "invalid {");
    s.run(&["diff", "a", "b"], 0);
    s.run(&["diff", "a", "b", "--fail-on", "regression"], 1);
    s.run(&["diff", "b", "a", "--fail-on", "review"], 0);
    s.write(
        "b/src/lib.rt",
        &GOOD.replace("result.1 ≡ owner", "result.1 ≡ 0"),
    );
    s.run(&["diff", "a", "b", "--fail-on", "regression"], 0);
    s.run(&["diff", "a", "b", "--fail-on", "review"], 1);
    s.write("b/src/lib.rt", "fn f(){");
    s.run(&["diff", "a", "b", "--json"], 2);
}

#[test]
fn bad_arguments_and_empty_inputs_fail_clearly() {
    let s = Sandbox::create();
    s.write("a.rt", "fn f()->External{}");
    s.write("b.rt", "// no functions");
    s.run(&["diff", "a.rt", "b.rt"], 2);
    s.run(&["diff", "a.rt", "."], 2);
    s.run(&["diff", "a.rt", "b.rt", "--fail-on", "anything"], 2);
    s.run(&["diff", "a.rt", "b.rt", "--json", "--markdown"], 2);
    s.run(&["diff", "a.rt"], 2);
    s.run(&["analyze", "a.rt", "--json", "--gaps-only"], 2);
}

#[test]
fn markdown_keeps_file_names_inside_table_cells() {
    let s = Sandbox::create();
    s.write("before.rt", GOOD);
    s.write("a|<x>.rt", WEAK);
    let o = s.run(&["diff", "before.rt", "a|<x>.rt", "--markdown"], 0);
    let text = String::from_utf8(o.stdout).unwrap();
    assert!(text.contains("result.1"));
    assert!(!text.contains("a|<x>"));
    let gaps = s.run(&["analyze", "a|<x>.rt", "--gaps-only"], 0);
    let text = String::from_utf8(gaps.stdout).unwrap();
    assert!(text.contains("result.1 unmentioned"));
    assert!(!text.contains("result.0"));
}

#[test]
fn type_only_edits_reanalyze_unchanged_callers_in_git() {
    let repo = Sandbox::create();
    repo.git(&["init", "-q"]);
    repo.write("src/lib.rt", "mod models; mod api;");
    repo.write("src/models.rt", "pub struct Slot<T>{pub item:T}");
    repo.write(
        "src/api.rt",
        "use crate::models::Slot; fn f()->Slot<u8> ensures {result.item ≡ 0} {}",
    );
    repo.write("unrelated/src/lib.rt", "fn invalid() {");
    repo.git(&["add", "."]);
    repo.git(&["commit", "-qm", "base"]);
    repo.write(
        "src/models.rt",
        "pub struct Slot<T>{pub item:T, pub owner:u32}",
    );
    repo.git(&["commit", "-qam", "add field only"]);
    repo.write("src/models.rt", "uncommitted {");
    let out = repo.run(
        &[
            "diff",
            "--git",
            "HEAD^",
            "HEAD",
            "--json",
            "--fail-on",
            "regression",
        ],
        1,
    );
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["summary"]["regressions"], 1);
    assert_eq!(report["findings"][0]["field"], "result.owner");
    assert_eq!(report["findings"][0]["path"], "src/api.rt");
}

#[test]
fn directory_snapshots_resolve_their_own_definitions() {
    let s = Sandbox::create();
    for folder in ["before", "after"] {
        s.write(
            &format!("{folder}/lib.rt"),
            "mod state; fn get()->state::Item<u64> ensures {result.id ≡ 0} {}",
        );
    }
    s.write("before/state.rt", "pub struct Item<T>{id:T}");
    s.write("after/state.rt", "pub struct Item<T>{id:T, count:u8}");
    let a = s.run(&["analyze", "after", "--gaps-only", "--fail-on-gap"], 1);
    assert!(String::from_utf8(a.stdout)
        .unwrap()
        .contains("result.count"));
    s.run(&["diff", "before", "after", "--fail-on", "regression"], 1);
}

#[test]
fn direct_file_reports_only_that_file_with_adjacent_context() {
    let repo = Sandbox::create();
    repo.write("lib.rt", "mod store; mod api; fn unrelated()->u8{}");
    repo.write("store.rt", "pub struct Row {pub key:u64,pub valid:bool}");
    repo.write(
        "api.rt",
        "use crate::store::Row; fn api()->Row ensures { result.key ≡ 1 } {}",
    );
    let out = repo.run(&["analyze", "api.rt", "--json", "--fail-on-gap"], 1);
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["summary"]["functions"], 1);
    assert_eq!(
        v["files"][0]["functions"][0]["branches"][0]["fields"]["result.valid"],
        "unmentioned"
    );
    assert_eq!(v["files"][0]["path"], "api.rt");
}

#[test]
fn git_review_of_logical_changes_reaches_unchanged_api() {
    let repo = Sandbox::create();
    repo.git(&["init", "-q"]);
    let model = "pub struct Id{raw:u8} impl Model for Id {
        ghost Value = { ℕ }; ghost Id = { λ raw. raw }; }";
    repo.write(
        "src/lib.rt",
        "mod data; pub fn zero()->data::Id ensures {result ≡ 0} {}",
    );
    repo.write("src/data.rt", model);
    repo.git(&["add", "."]);
    repo.git(&["commit", "-qm", "original model"]);
    repo.write(
        "src/data.rt",
        &model.replace("λ raw. raw", "λ raw. raw % 2"),
    );
    repo.git(&["commit", "-qam", "use parity as the public value"]);
    let out = repo.run(
        &[
            "diff",
            "--git",
            "HEAD^",
            "HEAD",
            "--json",
            "--fail-on",
            "review",
        ],
        1,
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["summary"]["review"], 1);
    assert_eq!(v["summary"]["regressions"], 0);
    assert_eq!(v["findings"][0]["path"], "src/lib.rt");
    assert_eq!(v["findings"][0]["reason"], "logical output model changed");
    assert!(!v.to_string().contains("raw"));
}

#[test]
fn cli_separates_trait_members_and_unknown_specs_from_value_gaps() {
    let repo = Sandbox::create();
    repo.write(
        "example.rt",
        "fn shape()->impl Shape ensures { result-Shape.size ≡ 8 } {}
        struct Pair{left:u8,right:u8}
        fn pair()->Pair spec { λ run. total (λ _. any_effects) requires run
                              (λ _ result. specs.ok result) } {}",
    );
    let out = repo.run(&["analyze", "example.rt", "--json", "--fail-on-gap"], 1);
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["summary"]["gaps"], 1);
    assert_eq!(v["summary"]["unknown"], 2);
    assert_eq!(v["summary"]["unknown_only_functions"], 1);
    assert_eq!(v["summary"]["abstract_outputs"], 1);
    assert_eq!(v["summary"]["spec_functions"], 1);
    let f = &v["files"][0]["functions"];
    assert_eq!(f[0]["abstract_outputs"]["result"], "impl_trait");
    assert_eq!(f[0]["trait_members"][0], "result-Shape.size");
    assert_eq!(f[1]["specs"][0], "total");
    let text = String::from_utf8(repo.run(&["analyze", "example.rt"], 0).stdout).unwrap();
    assert!(text.contains("result-Shape.size"));
    assert!(text.contains("result (impl Trait)"));
}

#[test]
fn diff_finds_missing_post_inside_a_triple() {
    let s = Sandbox::create();
    let a = "fn select(x:u8)->u8 spec { λ run. total (λ _ _. any_effects) (λ _ _. ⊤)
                                       run (λ _ x result. result ≡ x) } {}";
    s.write("before.rt", a);
    s.write("after.rt", &a.replace("result ≡ x", "⊤"));
    let o = s.run(
        &[
            "diff",
            "before.rt",
            "after.rt",
            "--fail-on",
            "regression",
            "--markdown",
        ],
        1,
    );
    let text = String::from_utf8(o.stdout).unwrap();
    assert!(text.contains("equality → unmentioned"));
}

#[test]
fn bazel_build_only_changes_recheck_consumers_in_git() {
    let s = Sandbox::create();
    s.git(&["init", "-q"]);
    for dir in ["a", "b"] {
        s.write(&format!("{dir}/BUILD.bazel"), "rattle_library(name='data')");
    }
    s.write("a/src/lib.rt", "pub struct Row{id:u8}");
    s.write("b/src/lib.rt", "pub struct Row{id:u8,owner:u8}");
    s.write(
        "api/BUILD.bazel",
        "rattle_library(name='api',deps=['//a:data'])",
    );
    s.write(
        "api/src/lib.rt",
        "use data::Row; fn read()->Row ensures {result.id ≡ 1} {}",
    );
    s.git(&["add", "."]);
    s.git(&["commit", "-qm", "base"]);
    s.write(
        "api/BUILD.bazel",
        "rattle_library(name='api',deps=['//b:data'])",
    );
    s.git(&["commit", "-qam", "redirect dependency"]);
    let out = s.run(&["analyze", ".", "--bazel", "--json", "--fail-on-gap"], 1);
    let result: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(result["files"].as_array().unwrap().len(), 3);
    assert_eq!(result["summary"]["gaps"], 1);
    s.write("api/BUILD.bazel", "broken(");
    let out = s.run(
        &[
            "diff",
            "--bazel",
            "--git",
            "HEAD^",
            "HEAD",
            "--json",
            "--fail-on",
            "regression",
        ],
        1,
    );
    let result: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(result["summary"]["regressions"], 1);
    assert_eq!(result["findings"][0]["path"], "api/src/lib.rt");
    assert_eq!(result["findings"][0]["field"], "result.owner");
    s.run(
        &["diff", "--git", "HEAD^", "HEAD", "--fail-on", "regression"],
        0,
    );
}

#[test]
fn directory_comparison_takes_each_snapshots_own_bazel_types() {
    let s = Sandbox::create();
    for side in ["old", "new"] {
        s.write(
            &format!("{side}/dep/BUILD.bazel"),
            "rattle_library(name='dep')",
        );
        s.write(
            &format!("{side}/app/BUILD.bazel"),
            "rattle_library(name='app', deps=['//dep'])",
        );
        s.write(
            &format!("{side}/app/src/lib.rt"),
            "fn read()->dep::Row ensures {result.id ≡ 1} {}",
        );
    }
    s.write("old/dep/src/lib.rt", "pub struct Row{id:u8}");
    s.write("new/dep/src/lib.rt", "pub struct Row{id:u8,owner:u8}");
    s.run(
        &["diff", "old", "new", "--bazel", "--fail-on", "regression"],
        1,
    );
    s.run(&["analyze", "old/dep/src/lib.rt", "--bazel"], 2);
}

#[test]
fn triage_json_adds_a_complete_ranked_index_to_the_raw_scan() {
    let s = Sandbox::create();
    s.write(
        "p.rt",
        "fn blank()->u8 {}\nstruct P{a:u8,b:u8}\nfn set(x:&mut P){ x.a = 0; }",
    );
    let raw = s.run(&["analyze", "p.rt", "--json"], 0);
    let ranked = s.run(&["analyze", "p.rt", "--fail-on-priority", "--json"], 1);
    let mut scan: serde_json::Value = serde_json::from_slice(&ranked.stdout).unwrap();
    let triage = scan.as_object_mut().unwrap().remove("triage").unwrap();
    assert_eq!(
        scan,
        serde_json::from_slice::<serde_json::Value>(&raw.stdout).unwrap()
    );
    assert_eq!(scan["summary"]["gaps"], 3);
    for tier in ["priority", "review", "backlog"] {
        assert_eq!(triage[tier], 1);
    }
    let rows = triage["findings"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["reason"], "sibling_write");
    assert_eq!(rows[0]["path"], "p.rt");
    assert_eq!(rows[0]["declaration_line"], 3);
    assert_eq!(rows[0]["write_line"], 3);
    assert_eq!(rows[1]["reason"], "direct_write");
    assert_eq!(rows[2]["function"], "blank");
    assert!(rows[2].get("suggestion").is_none());
    let text = String::from_utf8(s.run(&["analyze", "p.rt", "--triage"], 0).stdout).unwrap();
    assert!(text.contains("Priority 1 | Review 1 | Backlog 1"));
    assert!(text.contains("ensures { x.new.b ≡ x.old.b }"));
    assert!(!text.contains("blank"));
}

#[test]
fn priority_is_opt_in_and_never_weakens_strict_or_diff_checks() {
    let s = Sandbox::create();
    s.write("before.rt", "fn read()->u8 ensures {result ≡ 0} {0}");
    s.write("after.rt", "fn read()->u8 {0}");
    s.run(&["analyze", "after.rt", "--fail-on-priority"], 0);
    s.run(&["analyze", "after.rt", "--fail-on-gap", "--triage"], 1);
    s.run(
        &["diff", "before.rt", "after.rt", "--fail-on", "regression"],
        1,
    );
    s.run(
        &["analyze", "after.rt", "--fail-on-gap", "--fail-on-priority"],
        2,
    );
    s.run(&["analyze", "after.rt", "--gaps-only", "--triage"], 2);
    s.write("empty.rt", "fn unit() {}");
    s.run(&["analyze", "empty.rt", "--fail-on-priority"], 2);
}

#[test]
fn body_edits_change_priority_without_changing_contract_evidence() {
    let s = Sandbox::create();
    let src = "struct P{a:u8,b:u8} fn edit(x:&mut P){}";
    s.write("before.rt", src);
    s.write("after.rt", &src.replace("{}", "{ x.a = 0; }"));
    s.run(&["analyze", "before.rt", "--fail-on-priority"], 0);
    s.run(&["analyze", "after.rt", "--fail-on-priority"], 1);
    let out = s.run(&["diff", "before.rt", "after.rt", "--json"], 0);
    let diff: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(diff["findings"], serde_json::json!([]));
}

#[test]
fn assessments_preserve_raw_rows_and_strict_exit_status() {
    let s = Sandbox::create();
    s.write("a.rt", include_str!("../examples/review.rt"));
    s.write(
        "b.rt",
        "trait Base{ghost count:{ℕ};}
        fn instance()->impl Base ensures {result-Base.count ≡ 2} {}
        fn read(v:u8)->u8 ensures {v ≡ 2} {}",
    );
    let raw = s.run(&["analyze", "--json"], 0);
    let ranked = s.run(&["analyze", "--fail-on-priority", "--json"], 0);
    let mut doc: serde_json::Value = serde_json::from_slice(&ranked.stdout).unwrap();
    let triage = doc.as_object_mut().unwrap().remove("triage").unwrap();
    assert_eq!(
        doc,
        serde_json::from_slice::<serde_json::Value>(&raw.stdout).unwrap()
    );
    assert_eq!(triage["review"], 3);
    assert_eq!(
        triage["review_summary"],
        serde_json::json!({"candidate":1,"explained":1,"open":1})
    );
    let rows = triage["findings"].as_array().unwrap();
    assert_eq!(rows[0]["assessment"]["signal"], "guarded_update");
    assert_eq!(rows[0]["assessment"]["source_line"], 11);
    assert_eq!(rows[1]["assessment"]["status"], "explained");
    assert!(rows[1].get("suggestion").is_none());
    assert_eq!(rows[2]["assessment"]["status"], "open");
    assert!(rows[2]["assessment"].get("source_line").is_none());
    let out = s.run(&["analyze", "--triage", "--fail-on-gap"], 1);
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("Candidate 1 | Explained 1 | Open 1"));
    assert!(text.contains("ensures { (q.new.limit ≡ q.old.limit) ⊎ (q.new.limit ≡ requested) }"));
}

#[test]
fn guarded_choice_improves_an_omission_but_weakens_a_preservation_promise() {
    let s = Sandbox::create();
    let src = include_str!("../examples/review.rt");
    let point = "\n    ensures";
    let choice = "ensures { (q.new.limit ≡ q.old.limit) ⊎ (q.new.limit ≡ requested) }";
    s.write("gap.rt", src);
    s.write(
        "choice.rt",
        &src.replace(point, &format!("\n    {choice}{point}")),
    );
    s.write(
        "kept.rt",
        &src.replace(
            point,
            &format!("\n    ensures {{ q.new.limit ≡ q.old.limit }}{point}"),
        ),
    );
    s.run(&["analyze", "choice.rt", "--fail-on-gap"], 0);
    s.run(
        &["diff", "gap.rt", "choice.rt", "--fail-on", "regression"],
        0,
    );
    s.run(
        &["diff", "choice.rt", "gap.rt", "--fail-on", "regression"],
        1,
    );
    s.run(
        &["diff", "kept.rt", "choice.rt", "--fail-on", "regression"],
        1,
    );
}

const MEASURED: &str = "struct Settings{mode:u8,limit:u8}
fn defaults()->Settings ensures {specs.cost result ≡ 1} {}";
const MEASURE: &str = "pub cost : Settings → ℕ\ncost (make _ n) = n";

#[test]
fn optional_helpers_are_rooted_and_visible_in_cli_reports() {
    let s = Sandbox::create();
    s.write("crate/src/lib.rt", MEASURED);
    s.write("crate/specs/Lib.antt", MEASURE);
    s.run(&["analyze", "crate", "--fail-on-gap"], 0);
    s.run(&["analyze", "crate/src/lib.rt", "--specs"], 2);
    s.run(
        &["diff", "crate/src/lib.rt", "crate/src/lib.rt", "--specs"],
        2,
    );
    let o = s.run(
        &["analyze", "crate", "--specs", "--fail-on-gap", "--json"],
        1,
    );
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["files"].as_array().unwrap().len(), 1);
    assert_eq!(v["files"][0]["functions"][0]["spec_helper"]["name"], "cost");
    assert_eq!(v["summary"]["unknown"], 0);
    assert_eq!(v["summary"]["gaps"], 1);
    let o = s.run(&["analyze", "crate", "--specs", "--bazel"], 0);
    assert!(String::from_utf8(o.stdout)
        .unwrap()
        .contains("specs.cost (specs/Lib.antt, line 2)"));
}

#[test]
fn helper_only_changes_recheck_unchanged_sources_in_git_and_directories() {
    let s = Sandbox::create();
    s.git(&["init", "-q"]);
    s.write("pkg/src/lib.rt", MEASURED);
    let both = "pub cost : Settings → ℕ\ncost (make m n) = total m n";
    s.write("pkg/specs/Lib.antt", both);
    s.git(&["add", "."]);
    s.git(&["commit", "-qm", "both"]);
    s.write("pkg/specs/Lib.antt", MEASURE);
    s.git(&["commit", "-qam", "drop mode"]);
    s.write("pkg/specs/Lib.antt", both);
    s.run(
        &["diff", "--git", "HEAD^", "HEAD", "--fail-on", "regression"],
        0,
    );
    let o = s.run(
        &[
            "diff",
            "--git",
            "HEAD^",
            "HEAD",
            "--specs",
            "--json",
            "--fail-on",
            "regression",
        ],
        1,
    );
    let d: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(d["summary"]["regressions"], 1);
    assert_eq!(d["findings"][0]["field"], "result.mode");
    assert_eq!(d["findings"][0]["path"], "pkg/src/lib.rt");
    s.write("new/src/lib.rt", MEASURED);
    s.write("new/specs/Lib.antt", MEASURE);
    s.run(
        &["diff", "pkg", "new", "--specs", "--fail-on", "regression"],
        1,
    );
    s.write("new/specs/Lib.antt", &both.replace("total", "minimum"));
    s.run(&["diff", "pkg", "new", "--specs", "--fail-on", "review"], 1);
    s.write("new/specs/Lib.antt", &format!("-- comment\n{both}"));
    s.run(&["diff", "pkg", "new", "--specs", "--fail-on", "review"], 0);
}

#[cfg(unix)]
#[test]
fn symlinked_helper_is_not_used() {
    let repo = Sandbox::create();
    repo.write("package/src/lib.rt", MEASURED);
    repo.write("package/specs/Other.antt", MEASURE);
    std::os::unix::fs::symlink("Other.antt", repo.0.join("package/specs/Lib.antt")).unwrap();
    let out = repo.run(&["analyze", "package", "--specs", "--json"], 0);
    let scan: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(scan["summary"]["unknown"], 2);
}

fn survey(repo: &Sandbox, options: &[&str], code: i32) -> serde_json::Value {
    let mut args = vec!["survey", "--json"];
    args.extend_from_slice(options);
    serde_json::from_slice(&repo.run(&args, code).stdout).unwrap()
}

#[test]
fn survey_isolates_lex_and_scan_errors_without_weakening_analysis() {
    let s = Sandbox::create();
    s.write("a.rt", "fn broken() {");
    s.write("b.rt", "fn partial()->u8 {} fn");
    s.write("c.rt", "fn good()->u8 ensures {result ≡ 1} {1}");
    s.run(&["analyze", ".", "--json"], 2);
    let v = survey(&s, &[], 1);
    assert_eq!(v["schema_version"], 1);
    assert_eq!(v["scanned_files"], 1);
    assert_eq!(v["files_with_functions"], 1);
    assert_eq!(v["regular_files"], 3);
    assert_eq!(v["counts"]["analyzed"], 1);
    assert_eq!(v["counts"]["fully_referenced"], 1);
    assert_eq!(v["counts"]["with_reference"], 1);
    assert_eq!(v["errors"]["a.rt"], "expected closing }");
    assert_eq!(v["errors"]["b.rt"], "line 1: missing function name");
    assert!(v["files"]["b.rt"].is_null());
    assert_eq!(v["files"]["c.rt"]["counts"], v["counts"]);
}

#[test]
fn survey_distinguishes_skipped_signatures_from_unvisited_tokens() {
    let s = Sandbox::create();
    s.write(
        "lib.rt",
        r#"
        // fn commented_out() {}
        type Alias = fn(u8);
        trait Interface { fn ignored()->u8; }
        struct Row{id:u8}
        impl Row { fn read(&self)->u8 { "fn quoted()"; fn nested() {} } }
        fn empty() {}
        fn generic<T>(a:T)->u8 ensures {result ≡ 0} {0}
        fn broken_signature;
    "#,
    );
    let v = survey(&s, &["."], 0);
    let c = &v["counts"];
    assert_eq!(c["named_fn_tokens"], 5);
    assert_eq!(c["outside_scope"], 2);
    assert_eq!(c["analyzed"], 2);
    assert_eq!(c["skipped"], 2);
    assert_eq!(c["no_output"], 1);
    assert_eq!(c["with_postcondition"], 1);
    assert_eq!(c["field_outcomes"], 2);
    assert_eq!(c["unmentioned_without_postcondition"], 1);
    assert_eq!(v["skip_reasons"]["unsupported signature"], 1);
    assert_eq!(v["files"]["lib.rt"]["skipped"].as_array().unwrap().len(), 2);
}

#[test]
fn survey_distinguishes_empty_inputs_type_only_files_and_partial_reports() {
    let s = Sandbox::create();
    s.run(&["survey"], 2);
    s.run(&["survey", "--git"], 2);
    s.write("type.rt", "struct Row{id:u8}");
    s.run(&["survey", "type.rt"], 2);
    s.run(&["survey", "--fail-on-gap"], 2);
    let out = s.run(&["survey"], 0);
    assert!(String::from_utf8(out.stdout).unwrap().contains("(n/a)"));
    s.write("type.rt", "fn unfinished() {");
    let v = survey(&s, &[], 1);
    assert_eq!(v["scanned_files"], 0);
    assert_eq!(v["regular_files"], 1);
    assert_eq!(v["counts"]["analyzed"], 0);
}

#[test]
fn survey_preserves_module_context_and_counts_opaque_state() {
    let s = Sandbox::create();
    s.write(
        "src/lib.rt",
        "mod data; use data::Row;
        fn read()->Row ensures {result.id ≡ 1} {}
        fn modify(row:&mut Row) ensures {Keeps row.old row.new} {}",
    );
    s.write("src/data.rt", "pub struct Row{id:u8,value:u8}");
    let v = survey(&s, &[], 0);
    let c = &v["counts"];
    assert_eq!(c["analyzed"], 2);
    assert_eq!(c["referenced"], 1);
    assert_eq!(c["unknown"], 2);
    assert_eq!(c["unknown_state"], 2);
    assert_eq!(c["unknown_only"], 1);
    assert_eq!(c["unmentioned"], 1);
    assert_eq!(c["unmentioned_without_postcondition"], 0);
}

#[test]
fn survey_resolves_bazel_and_local_specs_only_when_requested() {
    let s = Sandbox::create();
    s.write("pkg/src/lib.rt", MEASURED);
    s.write("pkg/specs/Lib.antt", MEASURE);
    s.write("dep/src/lib.rt", "pub struct Row{id:u8}");
    s.write("dep/BUILD.bazel", "rattle_library(name='data')");
    s.write(
        "api/BUILD.bazel",
        "rattle_library(name='api',deps=['//dep:data'])",
    );
    s.write(
        "api/src/lib.rt",
        "use data::Row; fn read()->Row ensures {result.id ≡ 1} {}",
    );
    let base = survey(&s, &[], 0);
    assert_eq!(base["counts"]["analyzed"], 1);
    assert_eq!(base["counts"]["unknown_state"], 0);
    assert_eq!(base["counts"]["unknown"], 2);
    assert_eq!(base["skip_reasons"]["unresolved imported result type"], 1);
    let v = survey(&s, &["--bazel", "--specs"], 0);
    assert_eq!(v["source_paths"], 3);
    assert_eq!(v["counts"]["analyzed"], 2);
    assert_eq!(v["counts"]["referenced"], 2);
    assert_eq!(v["counts"]["unknown"], 0);
    assert_eq!(v["counts"]["unmentioned"], 1);
}

#[cfg(unix)]
#[test]
fn survey_counts_links_once_and_includes_target_in_git_and_directories() {
    let s = Sandbox::create();
    s.git(&["init", "-q"]);
    s.write("target/src/lib.rt", "fn read()->u8 {}");
    std::os::unix::fs::symlink("target/src/lib.rt", s.0.join("copy.rt")).unwrap();
    std::os::unix::fs::symlink("missing", s.0.join("bad.rt")).unwrap();
    std::os::unix::fs::symlink(".", s.0.join("loop")).unwrap();
    s.git(&["add", "-f", "."]);
    s.git(&["commit", "-qm", "base"]);
    let local = survey(&s, &[], 0);
    assert_eq!(local["source_paths"], 3);
    assert_eq!(local["scanned_files"], 1);
    assert_eq!(local["symlinks"], serde_json::json!(["bad.rt", "copy.rt"]));
    s.run(&["analyze", "."], 2);
    s.write("target/src/lib.rt", "fn broken(){");
    s.write("untracked.rt", "fn dirty() {}");
    let git = survey(&s, &["--git", "HEAD"], 0);
    assert_eq!(git["files"], local["files"]);
    assert_eq!(git["symlinks"], local["symlinks"]);
    assert_eq!(git["source_paths"], local["source_paths"]);
    assert_eq!(git["mode"], "git");
    s.run(&["survey", "--git", "missing"], 2);
}

#[test]
fn signature_details_separate_result_and_state_and_are_opt_in() {
    let s = Sandbox::create();
    s.write(
        "src/lib.rt",
        "struct Row{id:u8,value:u8}
        fn write(s:&mut Row)->u8 ensures {s.new.id ≡ s.old.id} ensures {result ≡ 1} {}
        fn ignored() {}",
    );
    s.run(&["survey", "--signatures"], 2);
    let base = survey(&s, &[], 0);
    assert!(base["files"]["src/lib.rt"]["signatures"].is_null());
    let v = survey(&s, &["--signatures"], 0);
    let rows = v["files"]["src/lib.rt"]["signatures"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["name"], "write");
    assert_eq!(rows[0]["line"], 2);
    assert_eq!(rows[0]["state_pairs"], 2);
    assert_eq!(rows[0]["state_referenced"], 1);
    assert_eq!(rows[0]["referenced"], 2);
    assert_eq!(rows[0]["unmentioned"], 1);
    assert_eq!(v["counts"], base["counts"]);
}

#[cfg(unix)]
#[test]
fn bazel_aliases_supply_context_once_and_git_uses_the_committed_destination() {
    use std::os::unix::fs::symlink;
    let s = Sandbox::create();
    s.git(&["init", "-q"]);
    s.write(
        "app/lib.rt",
        "mod data; struct Key{owner:u8}
        fn store(s:&mut data::Row) ensures {s.new.key.owner ≡ 0} {}",
    );
    s.write(
        "vendor/row.rt",
        "pub struct Row{pub key:crate::Key}
        fn reset(s:&mut Row) ensures {s.new ≡ s.old} {}",
    );
    s.write("vendor/other.rt", "pub struct Row{pub key:u8}");
    let link = s.0.join("app/data.rt");
    symlink("../vendor/row.rt", &link).unwrap();
    s.git(&["add", "."]);
    s.git(&["commit", "-qm", "module alias"]);
    let v = survey(&s, &["--bazel"], 0);
    assert_eq!(v["scanned_files"], 3);
    assert_eq!(v["counts"]["analyzed"], 2);
    assert_eq!(v["counts"]["fully_referenced"], 2);
    assert_eq!(v["files"]["vendor/row.rt"]["counts"]["analyzed"], 1);
    assert!(v["files"]["app/data.rt"].is_null());
    assert_eq!(survey(&s, &[], 0)["counts"]["analyzed"], 0);
    fs::remove_file(&link).unwrap();
    symlink("../vendor/other.rt", &link).unwrap();
    let git = survey(&s, &["--bazel", "--git", "HEAD"], 0);
    assert_eq!(git["files"], v["files"]);
    assert_eq!(survey(&s, &["--bazel"], 0)["counts"]["analyzed"], 1);
    s.git(&["add", "."]);
    s.git(&["commit", "-qm", "redirect link"]);
    let diff = s.run(&["diff", "--git", "HEAD^", "HEAD", "--bazel", "--json"], 0);
    assert!(String::from_utf8(diff.stdout)
        .unwrap()
        .contains("app/lib.rt"));
}

#[cfg(unix)]
#[test]
fn aliases_cannot_escape_or_chain_or_supply_missing_modules() {
    use std::os::unix::fs::symlink;
    let s = Sandbox::create();
    s.write(
        "app/lib.rt",
        "mod escape; mod via; mod link; mod absolute;
        fn a(x:&mut escape::X) {} fn b(x:&mut via::X) {}
        fn c(x:&mut link::X) {} fn d(x:&mut absolute::X) {}",
    );
    s.write("app/x.rt", "pub struct X{i:u8}");
    s.write("external.rt", "pub struct X{i:u8}");
    symlink("../external.rt", s.0.join("app/escape.rt")).unwrap();
    symlink("missing/../x.rt", s.0.join("app/via.rt")).unwrap();
    symlink("alias.rt", s.0.join("app/link.rt")).unwrap();
    symlink("x.rt", s.0.join("app/alias.rt")).unwrap();
    symlink(s.0.join("app/x.rt"), s.0.join("app/absolute.rt")).unwrap();
    let v = survey(&s, &["app", "--bazel"], 0);
    assert_eq!(v["counts"]["skipped"], 4);
    assert_eq!(v["counts"]["analyzed"], 0);
    assert_eq!(v["scanned_files"], 2);
}

#[test]
fn spec_only_edits_reach_unchanged_callers_at_each_revision() {
    let repo = Sandbox::create();
    repo.git(&["init", "-q"]);
    repo.write("src/lib.rt", include_str!("../examples/ledger/src/lib.rt"));
    let src = include_str!("../examples/ledger/specs/Lib.antt");
    let spec = "specs/Lib.antt";
    repo.write(spec, src);
    repo.git(&["add", "."]);
    repo.git(&["commit", "-qm", "baseline"]);
    let args = [
        "diff",
        "--git",
        "HEAD^",
        "HEAD",
        "--specs",
        "--fail-on",
        "review",
    ];
    repo.write(spec, &format!("-- introduction\n{src}"));
    repo.git(&["commit", "-qam", "move only"]);
    repo.run(&args, 0);
    repo.write(spec, &src.replace("balance ≡ 0", "balance ≡ 1"));
    repo.git(&["commit", "-qam", "same fields, different constraint"]);
    repo.write(spec, src);
    let changed = repo.run(&args, 1);
    assert!(String::from_utf8(changed.stdout)
        .unwrap()
        .contains("referenced record predicate changed"));
    repo.write(
        spec,
        &src.replace("after.id ≡ before.id", "before.id ≡ before.id"),
    );
    repo.git(&["commit", "-qam", "remove id guarantee"]);
    repo.run(
        &[
            "diff",
            "--git",
            "HEAD^",
            "HEAD",
            "--specs",
            "--fail-on",
            "regression",
        ],
        1,
    );
}

#[test]
fn git_diff_detects_changed_module_guards_and_ignores_only_line_moves() {
    let repo = Sandbox::create();
    repo.git(&["init", "-q"]);
    repo.write("src/lib.rt", include_str!("../examples/queue/src/lib.rt"));
    let spec = include_str!("../examples/queue/specs/Lib.antt");
    let path = "specs/Lib.antt";
    repo.write(path, spec);
    repo.git(&["add", "."]);
    repo.git(&["commit", "-qm", "original"]);
    repo.write(path, &format!("-- comment\n{spec}"));
    repo.git(&["commit", "-qam", "shift module"]);
    repo.run(
        &[
            "diff",
            "--git",
            "HEAD^",
            "HEAD",
            "--specs",
            "--fail-on",
            "review",
        ],
        0,
    );
    repo.write(path, &spec.replace("Valid before →", "Other before →"));
    repo.git(&["commit", "-qam", "change premise"]);
    let out = repo.run(
        &[
            "diff",
            "--git",
            "HEAD^",
            "HEAD",
            "--specs",
            "--fail-on",
            "regression",
            "--json",
        ],
        1,
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["summary"]["regressions"], 2);
}

#[test]
fn a_spec_only_edit_inside_an_applied_callback_reaches_git_diff() {
    let repo = Sandbox::create();
    repo.git(&["init", "-q"]);
    repo.write("src/lib.rt", include_str!("../examples/wallet/src/lib.rt"));
    let spec = include_str!("../examples/wallet/specs/Lib.antt");
    repo.write("specs/Lib.antt", spec);
    repo.git(&["add", "."]);
    repo.git(&["commit", "-qm", "original"]);
    repo.write("specs/Lib.antt", &spec.replace("balance ≡ 0", "owner ≡ 0"));
    repo.git(&["commit", "-qam", "weaken callback"]);
    repo.write("specs/Lib.antt", spec);
    let out = repo.run(
        &[
            "diff",
            "--git",
            "HEAD^",
            "HEAD",
            "--specs",
            "--fail-on",
            "regression",
            "--json",
        ],
        1,
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["summary"]["regressions"], 1);
    assert!(String::from_utf8(out.stdout)
        .unwrap()
        .contains("w.new.balance"));
}

#[test]
fn git_diff_surfaces_a_lost_constructor_guard_in_an_unchanged_caller() {
    let repo = Sandbox::create();
    repo.git(&["init", "-q"]);
    repo.write("src/lib.rt", include_str!("../examples/counter/src/lib.rt"));
    let spec = include_str!("../examples/counter/specs/Lib.antt");
    repo.write("specs/Lib.antt", spec);
    repo.git(&["add", "."]);
    repo.git(&["commit", "-qm", "original"]);
    repo.write(
        "specs/Lib.antt",
        &spec.replace("(after.owner ≡ before.owner) × ", ""),
    );
    repo.git(&["commit", "-qam", "drop owner from the some case"]);
    repo.write("specs/Lib.antt", spec);
    let out = repo.run(
        &[
            "diff",
            "--git",
            "HEAD^",
            "HEAD",
            "--specs",
            "--fail-on",
            "regression",
            "--json",
        ],
        1,
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["summary"]["regressions"], 1);
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("requested matches some") && text.contains("c.new.owner"));
}

#[test]
fn omission_survey_uses_the_requested_tree_and_keeps_all_gaps() {
    let s = Sandbox::create();
    s.git(&["init", "-q"]);
    s.write(
        "src/lib.rt",
        "pub struct State { id:u8, size:u32, flag:bool }
fn update(x:&mut State) ensures { specs.Same x.old x.new } {
    x.size = 0;
}",
    );
    s.write(
        "specs/Lib.antt",
        "pub Same : State → State → Type 0\nSame a b = a.id ≡ b.id",
    );
    s.git(&["add", "."]);
    s.git(&["commit", "-qm", "example"]);
    s.run(&["survey", "--omissions"], 2);
    let text = String::from_utf8(s.run(&["survey", "--omissions", "--specs"], 0).stdout).unwrap();
    assert!(text.contains("Predicate omissions 2 | candidates 1"));
    assert!(text.contains("[candidate] src/lib.rt:3") && !text.contains("x.new.flag"));
    let triage = s.run(
        &["analyze", "--triage", "--specs", "--fail-on-gap", "--json"],
        1,
    );
    let gaps: serde_json::Value = serde_json::from_slice(&triage.stdout).unwrap();
    assert_eq!(gaps["triage"]["findings"].as_array().unwrap().len(), 2);
    assert_eq!(gaps["triage"]["priority"], 1);
    // A method call blocks the older sibling-write heuristic. Only
    // the review-tier omissions without direct evidence can be grouped.
    s.write(
        "src/lib.rt",
        "pub struct State { id:u8, size:u32, flag:bool }
fn update(x:&mut State) ensures { specs.Same x.old x.new } {
    x.refresh(); x.size = 0;
}",
    );
    let brief = s.run(&["analyze", "--triage", "--specs"], 0);
    assert!(String::from_utf8(brief.stdout)
        .unwrap()
        .contains("grouped here"));
    s.write("src/lib.rt", "fn replacement() {}");
    let survey = |args: &[&str]| {
        serde_json::from_slice::<serde_json::Value>(&s.run(args, 0).stdout).unwrap()
    };
    let baseline = survey(&["survey", "--git", "HEAD", "--specs", "--json"]);
    let report = survey(&[
        "survey",
        "--git",
        "HEAD",
        "--specs",
        "--omissions",
        "--json",
    ]);
    assert!(baseline.get("predicate_omissions").is_none());
    assert_eq!(report["counts"], baseline["counts"]);
    assert_eq!(report["predicate_omissions"]["candidates"], 1);
    assert_eq!(report["predicate_omissions"]["no_local_write"], 1);
    let rows = report["files"]["src/lib.rt"]["predicate_omissions"]
        .as_array()
        .unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().any(|r| r["signal"] == "final_literal"
        && r["source_line"] == 3
        && r["status"] == "candidate"));
    assert_eq!(
        survey(&["survey", "--specs", "--omissions", "--json"])["predicate_omissions"]["total"],
        0
    );
}

#[test]
fn lack_of_mutation_does_not_hide_omitted_return_fields() {
    let s = Sandbox::create();
    s.write(
        "src/lib.rt",
        "pub struct Pair { a:u8, b:u8 }
fn make() -> Pair ensures { specs.Valid result } { helper() }",
    );
    s.write(
        "specs/Lib.antt",
        "pub Valid : Pair → Type 0\nValid x = x.a ≡ 0",
    );
    let out = s.run(&["analyze", "--triage", "--specs"], 0);
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(
        text.contains("result.b") && !text.contains("grouped here"),
        "{text}"
    );
}
