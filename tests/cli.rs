use std::process::{Command, Output};
fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rattle-cover"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn report_is_json_and_informational_by_default() {
    let out = run(&["analyze", "examples", "--json"]);
    assert!(out.status.success());
    let r: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(r["schema_version"], 2);
    assert_eq!(r["summary"]["gaps"], 6);
    assert_eq!(r["summary"]["functions"], 11);
    assert_eq!(
        r["files"][0]["functions"][0]["branches"][0]["fields"]["result.1"],
        "unmentioned"
    );
}

#[test]
fn cache_example_separates_preserved_map_and_unmentioned_counter() {
    let out = run(&["analyze", "examples/cache.rt", "--json", "--fail-on-gap"]);
    assert_eq!(out.status.code(), Some(1));
    let r: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let f = &r["files"][0]["functions"][0];
    assert_eq!(f["abstract_outputs"]["self.new.values"], "library");
    assert_eq!(f["branches"][0]["fields"]["self.new.values"], "preserved");
    assert_eq!(f["branches"][0]["fields"]["self.new.hits"], "unmentioned");
}

#[test]
fn opt_in_gate() {
    let failed = run(&["analyze", "examples/booking.rt", "--fail-on-gap"]);
    assert_eq!(failed.status.code(), Some(1));
    assert!(String::from_utf8(failed.stdout)
        .unwrap()
        .contains("unmentioned"));
    assert!(
        run(&["analyze", "--fail-on-gap", "examples/booking_fixed.rt"])
            .status
            .success()
    );
}

#[test]
fn errors_are_distinct_from_gaps() {
    for input in ["--bogus", "missing.rt", "Cargo.toml"] {
        assert_eq!(run(&["analyze", input]).status.code(), Some(2));
    }
}

#[test]
fn state_gaps_and_preservation_in_json() {
    let failed = run(&["analyze", "examples/state.rt", "--json", "--fail-on-gap"]);
    assert_eq!(failed.status.code(), Some(1));
    let r: serde_json::Value = serde_json::from_slice(&failed.stdout).unwrap();
    let fields = &r["files"][0]["functions"][0]["branches"][0]["fields"];
    assert_eq!(fields["self.new.slot"], "preserved");
    assert_eq!(fields["self.new.owner"], "unmentioned");
    assert_eq!(r["summary"]["gaps"], 1);
    assert!(
        run(&["analyze", "examples/state_fixed.rt", "--fail-on-gap"])
            .status
            .success()
    );
}

#[test]
fn logical_timer_fixture_exposes_only_the_rejected_state() {
    let out = run(&[
        "analyze",
        "examples/logical.rt",
        "--gaps-only",
        "--fail-on-gap",
    ]);
    assert_eq!(out.status.code(), Some(1));
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("result ≡ false  t.new unmentioned (Model only)"));
    assert!(!text.contains("minutes"));
    assert!(text.contains("Unmentioned 1"));
}

#[test]
fn meter_example_distinguishes_missing_context_from_an_ignored_field() {
    let raw = run(&["analyze", "examples/meter", "--json"]);
    let scan: serde_json::Value = serde_json::from_slice(&raw.stdout).unwrap();
    assert_eq!(scan["summary"]["unknown"], 2);
    let linked = run(&["analyze", "examples/meter", "--specs", "--gaps-only"]);
    assert!(linked.status.success());
    let text = String::from_utf8(linked.stdout).unwrap();
    assert!(text.contains("result.reading unmentioned"));
    assert!(!text.contains("result.units unmentioned"));
}
