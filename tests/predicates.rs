use rattle_cover::{analyze_bazel_files, analyze_files, Evidence::*, Function};
use std::collections::BTreeMap;

const TYPES: &str = "struct Pair { a:u8, b:u8 } struct Outer { p:Pair, c:u8 }";
fn check(code: &str, spec: &str) -> Function {
    let files = BTreeMap::from([
        ("src/lib.rt".into(), format!("{TYPES} {code}")),
        ("specs/Lib.antt".into(), spec.into()),
    ]);
    analyze_files(&files)
        .unwrap()
        .remove("src/lib.rt")
        .unwrap()
        .functions
        .remove(0)
}
const CALL: &str = "fn f(x:&mut Outer) ensures { specs.P x.old x.new } {}";
fn equation(body: &str) -> Function {
    check(
        CALL,
        &format!("pub P : Outer → Outer → Type 0\nP old new = {body}"),
    )
}

#[test]
fn record_chains_substitute_projections_and_primed_parameters() {
    let f = check(
        CALL,
        "abbrev pub Same : (x y : Pair) → Type 0
Same x y = (x.a ≡ y.a) × Reads y.b
pub record P (s : Outer)
    (s' : Outer) : Type 0 where
  pub link : Same s.p s'.p",
    );
    assert_eq!(f.predicates.len(), 2);
    let m = &f.branches[0].fields;
    assert_eq!(m["x.new.p.a"], Preserved);
    assert_eq!(m["x.new.p.b"], Mentioned);
    assert_eq!(m["x.new.c"], Unmentioned);
}
#[test]
fn whole_equality_in_both_directions_and_subrecord_calls() {
    for expr in ["new ≡ old", "old ≡ new"] {
        assert!(equation(expr).branches[0]
            .fields
            .values()
            .all(|v| *v == Preserved));
    }
    let f = check(
        "fn f(x:&mut Outer) ensures { specs.P x.new.p × (x.new.c ≡ 0) } {}",
        "pub P : Pair → Type 0\nP t = Ok t.a",
    );
    assert_eq!(f.branches[0].fields["x.new.p.b"], Unmentioned);
    assert_eq!(f.branches[0].fields["x.new.c"], Equality);
    assert_eq!(f.resolved_unknowns.values().sum::<usize>(), 2);
}
#[test]
fn resolving_result_does_not_transfer_preservation_from_a_different_argument() {
    let f=check("fn f(x:&mut Pair,y:&mut Pair)->Pair ensures { specs.P x.old y.new result (Add 1 2) } {}",
        "pub P : Pair → Pair → Pair → ℕ → Type 0\nP before after r n = (before.a ≡ after.a) × (r.b ≡ n)");
    let m = &f.branches[0].fields;
    assert_eq!(m["y.new.a"], Mentioned);
    assert_eq!(m["result.b"], Mentioned);
    assert_eq!(m["result.a"], Unmentioned);
    assert_eq!(m["x.new.a"], Unmentioned);
}
#[test]
fn opaque_uses_protect_their_subtree_across_clauses() {
    let f = equation("External new.p × (new.c ≡ old.c)");
    assert_eq!(f.branches[0].fields["x.new.p.a"], Unknown);
    assert_eq!(f.branches[0].fields["x.new.c"], Preserved);
    let f = check(
        "fn f(x:&mut Outer) ensures { specs.P x.new } ensures { Other x.new.p } {}",
        "pub P : Outer → Type 0\nP t = Ok t.p.a",
    );
    let m = &f.branches[0].fields;
    assert_eq!(m["x.new.p.a"], Mentioned);
    assert_eq!(m["x.new.p.b"], Unknown);
    assert_eq!(m["x.new.c"], Unmentioned);
}
#[test]
fn guards_and_opaque_whole_records_cannot_expose_omissions() {
    for tail in [
        "Opaque new",
        "(H → new.p ≡ old.p)",
        "(F ⊎ new.p ≡ old.p)",
        "(Any (λ _. new.p ≡ old.p))",
        "(new.bad ≡ old.bad)",
    ] {
        let f = equation(&format!("(new.c ≡ old.c) × {tail}"));
        assert_eq!(f.branches[0].fields["x.new.p.a"], Unknown, "{tail}");
        assert_eq!(f.branches[0].fields["x.new.c"], Preserved, "{tail}");
    }
}
#[test]
fn record_update_credits_only_copied_fields() {
    let f = equation("new ≡ record old { p.a = new.p.a ; c = 4 }");
    let m = &f.branches[0].fields;
    assert_eq!(m["x.new.p.a"], Unknown);
    assert_eq!(m["x.new.p.b"], Preserved);
    assert_eq!(m["x.new.c"], Unknown);
    for body in [
        "new ≡ record new { c = 0 }",
        "new ≡ record old { bad = 0 }",
        "new ≡ record old { p = old.p ; p.a = 2 }",
        "H → new ≡ record old { p = old.p }",
    ] {
        assert!(equation(body).resolved_unknowns.is_empty(), "{body}");
    }
}
#[test]
fn ambiguous_recursive_and_malformed_definitions_fail_closed() {
    for spec in [
        "pub P : Outer → Type 0\nP a = Ok a.c",
        "pub P : Outer → Outer → Type 0\nP x x = Ok x.c",
        "pub P : Outer → Outer → Type 0\nP a b = Ok b.c\nP a b = Other b",
        "pub P : Outer → Outer → Type 0\nP a b = Ok b.c × P a b",
        "pub P : Outer → Outer → Type 0\nP a b = (Ok b.c",
        "pub P : Outer → Outer → Type 0\nP a b = Ok a.c",
        "pub P : Outer → Outer → Type 0\nP a b = λ b. Ok b.c",
        "pub P : Outer → Outer → Type 0\nP a b = Ok b.c\n    × Opaque b\nP a b = Ok a",
        "pub record P (s t : Outer) : Type 0 where\n  pub t : Ok t.c",
        "pub = : Outer → Type 0\n= a = Ok a.c",
    ] {
        let f = check(CALL, spec);
        assert!(f.resolved_unknowns.is_empty(), "{spec}");
        assert!(f.branches[0].fields.values().all(|v| *v == Unknown));
    }
}
#[test]
fn direct_dependencies_and_public_module_paths_are_required() {
    let mut files = BTreeMap::from([
        ("app/src/lib.rt".into(), "mod api;".into()),
        (
            "app/src/api.rt".into(),
            format!(
                "{TYPES} ghost {{ from Rattle.dep.specs.Check use Valid as P }}; {call}",
                call = CALL.replace("specs.P", "P")
            ),
        ),
        (
            "app/BUILD.bazel".into(),
            "rattle_library(name='app',deps=['//dep'])".into(),
        ),
        (
            "dep/BUILD.bazel".into(),
            "rattle_library(name='dep')".into(),
        ),
        ("dep/src/lib.rt".into(), TYPES.into()),
        ("dep/specs/Lib.antt".into(), "pub mod Check".into()),
        (
            "dep/specs/Check.antt".into(),
            "pub Valid : Outer → Outer → Type 0\nValid a b = a.c ≡ b.c".into(),
        ),
        (
            "wrong/specs/Lib.antt".into(),
            "pub P : Outer → Outer → Type 0\nP a b = a.p ≡ b.p".into(),
        ),
        ("wrong/src/lib.rt".into(), TYPES.into()),
    ]);
    let get = |r: &BTreeMap<String, rattle_cover::Review>| {
        r["app/src/api.rt"].functions[0].branches[0].fields["x.new.c"]
    };
    assert_eq!(get(&analyze_files(&files).unwrap()), Unknown);
    assert_eq!(get(&analyze_bazel_files(&files).unwrap()), Preserved);
    for (path, value) in [
        ("app/BUILD.bazel", "rattle_library(name='app')"),
        ("dep/specs/Lib.antt", "mod Check"),
    ] {
        let mut other = files.clone();
        other.insert(path.into(), value.into());
        assert_eq!(get(&analyze_bazel_files(&other).unwrap()), Unknown);
    }
    files
        .get_mut("app/src/api.rt")
        .unwrap()
        .push_str(" ghost { from Rattle.other.specs use Valid as P };");
    assert_eq!(get(&analyze_bazel_files(&files).unwrap()), Unknown);
}

#[test]
fn exact_projection_accessors_in_equalities_follow_actual_paths() {
    let spec="abbrev pub pick : Outer → Pair\npick z = z.p\npub P : Outer → Outer → Type 0\nP before after = pick after ≡ pick before";
    let f = check(CALL, spec);
    assert_eq!(f.predicates.len(), 2);
    assert_eq!(f.branches[0].fields["x.new.p.a"], Preserved);
    assert_eq!(f.branches[0].fields["x.new.c"], Unmentioned);
    let f = check(CALL, &spec.replace("z.p", "arbitrary z.p"));
    assert!(f.resolved_unknowns.is_empty());
    let f = check(
        CALL,
        &spec.replace("pick after ≡ pick before", "pick after ≡ pick before → X"),
    );
    assert!(f.resolved_unknowns.is_empty());
}

#[test]
fn guard_alone_is_insufficient_even_if_the_path_is_known() {
    assert!(equation("H → new.p.a ≡ old.p.a")
        .resolved_unknowns
        .is_empty());
    let f = equation("Ok new.c × (H → new.p.a ≡ old.p.a)");
    assert_eq!(f.branches[0].fields["x.new.p.a"], Unknown);
    assert_eq!(f.branches[0].fields["x.new.p.b"], Unmentioned);
}

#[test]
fn qualified_calls_follow_explicit_module_aliases_and_reject_scope_collisions() {
    let mut files=BTreeMap::from([
        ("src/lib.rt".into(),format!("{TYPES} {CALL}")),
        ("BUILD.bazel".into(),"rattle_library(name='app')".into()),
        ("specs/Lib.antt".into(),"pub mod Nested\nuse Rattle.app.specs.Nested as N\npub P : Outer → Outer → Type 0\nP old new = N.Keep old.p new.p".into()),
        ("specs/Nested.antt".into(),"pub Keep : Pair → Pair → Type 0\nKeep a b = a.a ≡ b.a".into())
    ]);
    let fields = |files: &_| {
        analyze_bazel_files(files).unwrap()["src/lib.rt"].functions[0].branches[0]
            .fields
            .clone()
    };
    assert_eq!(fields(&files)["x.new.p.a"], Preserved);
    assert_eq!(fields(&files)["x.new.p.b"], Unmentioned);
    files
        .get_mut("specs/Lib.antt")
        .unwrap()
        .push_str("\nuse Rattle.other.specs.Nested as N");
    assert_eq!(fields(&files)["x.new.p.a"], Unknown);
}
#[test]
fn unsupported_outcomes_and_opaque_values_stay_outside_the_pass() {
    let f=check("fn f(x:&mut Outer)->bool ensures { result ≡ true → specs.P x.new } ensures { result ≡ false → specs.P x.new } {}",
        "pub P : Outer → Type 0\nP t = Ok t.c");
    assert!(f.resolved_unknowns.is_empty());
    let f = check(
        "fn f(x:&mut Pair)->u8 ensures { specs.P result } {}",
        "pub P : ℕ → Type 0\nP t = Ok t",
    );
    assert!(f.predicates.is_empty());
}
