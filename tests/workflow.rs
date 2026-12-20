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
