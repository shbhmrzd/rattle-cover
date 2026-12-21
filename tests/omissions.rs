use rattle_cover::{
    analyze_files,
    review::{
        Signal::{self, *},
        Status,
    },
    Evidence, Function,
};
use std::collections::BTreeMap;

const SPEC: &str = "pub SameId : State → State → Type 0
SameId a b = a.id ≡ b.id";

fn inspect(post: &str, body: &str) -> Function {
    let src = format!(
        "pub struct Meta {{ a:u8, b:u8 }}
pub struct State {{ id:u8, size:u32, active:bool, items:Vec<u8>, meta:Meta, chosen:Option<Meta> }}
fn update(x:&mut State) {post} {{
{body}
}}"
    );
    analyze_files(&BTreeMap::from([
        ("src/lib.rt".into(), src),
        ("specs/Lib.antt".into(), SPEC.into()),
    ]))
    .unwrap()
    .remove("src/lib.rt")
    .unwrap()
    .functions
    .remove(0)
}

fn check(body: &str) -> Function {
    inspect("ensures { specs.SameId x.old x.new }", body)
}

fn signal(f: &Function, key: &str) -> Signal {
    f.predicate_omissions()
        .find(|r| r.field == format!("x.new.{key}"))
        .unwrap()
        .assessment
        .signal
}

#[test]
fn predicate_provenance_does_not_include_ordinary_gaps_or_unknowns() {
    for clause in [
        "",
        "ensures { x.new.id ≡ x.old.id }",
        "ensures { Unresolved x.new }",
    ] {
        assert_eq!(
            inspect(clause, "x.size = 0;").predicate_omissions().count(),
            0
        );
    }
    let f = check("x.size = 0;");
    assert_eq!(
        f.predicate_omissions().count(),
        f.resolved_unknowns["unmentioned"]
    );
    for r in f.predicate_omissions() {
        assert_eq!(r.outcome, 0);
        assert_eq!(f.branches[0].fields[&r.field], Evidence::Unmentioned);
        assert_ne!(r.field, "x.new.id");
        if r.field == "x.new.size" {
            assert_eq!(r.assessment.status, Status::Candidate);
            assert_eq!(r.assessment.source_line, Some(4));
        }
    }
}

#[test]
fn tail_signals_do_not_change_coverage() {
    for (body, kind) in [
        ("x.size = 0;", FinalLiteral),
        ("x.size = x.items.len();", FinalLength),
        ("x.size = checked::to_u32(x.items.len());", FinalLength),
    ] {
        let f = check(body);
        assert_eq!(signal(&f, "size"), kind);
        assert_eq!(f.branches, check("").branches);
        assert_eq!(signal(&f, "items"), NoLocalWrite);
    }
    assert_eq!(signal(&check("x.active = false;"), "active"), FinalLiteral);
}

#[test]
fn early_exits_shadowing_and_control_flow_prevent_promotion() {
    for body in [
        "if ok { return; } x.size = 0;",
        "run()?; x.size = 0;",
        "if ok { x.size = 0; }",
        "let x = other; x.size = 0;",
        "x.size = 0; x.refresh();",
        "x.size = other.items.len();",
        "stop!(); x.size = 0;",
        "x.size += 1;",
        "x.size = x.items.len() + 1;",
    ] {
        assert_eq!(signal(&check(body), "size"), FieldAssignment, "{body}");
    }
}

#[test]
fn only_direct_paths_are_ranked_and_whole_loans_stay_open() {
    for body in [
        "other.x.size = 0;",
        "assert!(x.size = 0);",
        "x.size == 0;",
        "x.compute().size = 0;",
        "pass(x);",
    ] {
        assert_eq!(signal(&check(body), "size"), NoLocalWrite, "{body}");
    }
    let f = check(
        "(x.size, x.active) = (1, true); x.items.extend_from_slice(data); pass(&mut x.meta);",
    );
    assert_eq!(signal(&f, "size"), FieldAssignment);
    assert_eq!(signal(&f, "active"), FieldAssignment);
    assert_eq!(signal(&f, "items"), CollectionEdit);
    assert_eq!(signal(&f, "meta.a"), MutableLoan);
    assert_eq!(signal(&f, "meta.b"), MutableLoan);
    assert!(f
        .predicate_omissions()
        .all(|r| r.assessment.status == Status::Open));
    let f = check("pass(&mut x.items); x.items.push(1); x.items = saved;");
    assert_eq!(signal(&f, "items"), FieldAssignment);
}

#[test]
fn require_an_unchanged_entry_snapshot_and_only_early_successes() {
    let body =
        |extra: &str| format!("let saved = x.items.to_vec(); {extra} x.items = saved; Err(e)");
    let f = inspect(
        "-> Result<u8,u8> ensures { specs.SameId x.old x.new }",
        &body("if done { return Ok(1); }"),
    );
    assert_eq!(signal(&f, "items"), ErrorRestore);
    assert!(f
        .predicate_omissions()
        .all(|o| o.field.starts_with("x.new.")));
    for extra in [
        "return Err(other);",
        "let saved = other;",
        "edit(&mut saved);",
        "run()?;",
        "return Ok(1).and_then(f);",
    ] {
        assert_eq!(
            signal(&check(&body(extra)), "items"),
            FieldAssignment,
            "{extra}"
        );
    }
    for src in [
        "let saved = x.meta.to_vec(); x.items = saved; Err(e)",
        "x.update(); let saved = x.items.to_vec(); x.items = saved; Err(e)",
    ] {
        assert_eq!(signal(&check(src), "items"), FieldAssignment);
    }
}

#[test]
fn shared_paths_remain_open_and_distinct_outcomes_keep_their_index() {
    let files = BTreeMap::from([
        (
            "src/lib.rt".into(),
            "pub struct Meta { a:u8, b:u8 }
pub struct State { id:u8, shared:&Meta }
fn f(x:&mut State) ensures { specs.SameId x.old x.new } {}"
                .into(),
        ),
        ("specs/Lib.antt".into(), SPEC.into()),
    ]);
    let review = analyze_files(&files).unwrap();
    let f = &review["src/lib.rt"].functions[0];
    assert_eq!(signal(f, "shared.now.a"), SharedProjection);
    assert!(f
        .predicate_omissions()
        .all(|r| r.assessment.status == Status::Open));

    let f=inspect("-> bool ensures { result ≡ true → specs.SameId x.old x.new } ensures { result ≡ false → specs.SameId x.old x.new }","x.size = 0;");
    let indices = f
        .predicate_omissions()
        .filter(|r| r.field == "x.new.size")
        .map(|r| {
            assert_eq!(r.assessment.signal, FieldAssignment);
            r.outcome
        })
        .collect::<Vec<_>>();
    assert_eq!(indices, [0, 1]);
}

#[test]
fn terminal_some_requires_a_complete_constructor_call() {
    let f = check("if matches!(v, V(..)) { x.prepare(); } x.chosen = Some(Meta { a, b });");
    assert_eq!(signal(&f, "chosen"), FinalSome);
    for src in [
        "x.chosen = Some(v).filter(ok);",
        "x.chosen = Some(a?);",
        "x.chosen = Some(a).or(b);",
        "x.chosen = Some(make!());",
        "if flag { x.chosen = Some(v); }",
    ] {
        assert_eq!(signal(&check(src), "chosen"), FieldAssignment, "{src}");
    }
}
