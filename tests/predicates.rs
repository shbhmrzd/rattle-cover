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
fn selectors_are_resolved_per_outcome_and_scalar_results_stay_outside() {
    let f=check("fn f(x:&mut Outer)->bool ensures { result ≡ true → specs.P x.new } ensures { result ≡ false → specs.P x.new } {}",
        "pub P : Outer → Type 0\nP t = Ok t.c");
    assert_eq!(f.branches.len(), 2);
    for b in &f.branches {
        assert_eq!(b.fields["x.new.c"], Mentioned);
        assert_eq!(b.fields["result"], Selector);
    }
    assert_eq!(f.resolved_unknowns["mentioned"], 2);
    let f = check(
        "fn f(x:&mut Pair)->u8 ensures { specs.P result } {}",
        "pub P : ℕ → Type 0\nP t = Ok t",
    );
    assert!(f.predicates.is_empty());
}

#[test]
fn anonymous_modules_inherit_only_the_shared_binders() {
    let f = check(
        CALL,
        "mod _ (t : Outer) where
  abbrev pub Valid : Type 0
  Valid = T t.p.b
mod _ (before : Outer) where
  mod _ (after : Outer) where
    pub record Step : Type 0 where
      pub kept : after.p.a ≡ before.p.a
      pub valid : Valid after
    abbrev pub P : Type 0
    P = Step",
    );
    assert_eq!(f.predicates.len(), 3);
    let b = &f.branches[0];
    assert_eq!(b.fields["x.new.p.a"], Preserved);
    assert_eq!(b.fields["x.new.p.b"], Mentioned);
    assert_eq!(b.fields["x.new.c"], Unmentioned);
}

#[test]
fn ancestor_and_sibling_calls_have_different_capture_lists() {
    let f = check(
        CALL,
        "mod _ (s : Outer) where
  abbrev pub Good : Type 0
  Good = Ok s.p.a
  mod _ (t : Outer) where
    abbrev pub With : Type 0
    With = Good × (s.c ≡ t.c)
  mod _ (t : Outer) where
    abbrev pub P : Type 0
    P = With t × Ok t.p.b",
    );
    let m = &f.branches[0].fields;
    assert_eq!(m["x.new.c"], Preserved);
    assert_eq!(m["x.new.p.a"], Unmentioned);
    assert_eq!(m["x.new.p.b"], Mentioned);
}

#[test]
fn implicit_types_and_forwarding_respect_arity() {
    let spec = "mod _ {T : Type 0} (k : Config) where
  pub Q : Outer → Outer → Type 0
  Q a b = a.p ≡ b.p
abbrev pub P : Outer → Outer → Type 0
P = Q cfg";
    let f = check(CALL, spec);
    assert_eq!(f.branches[0].fields["x.new.p.b"], Preserved);
    assert_eq!(f.predicates.len(), 2);
    for invalid in ["Q", "Q cfg cfg", "Unknown cfg", "P"] {
        let f = check(CALL, &spec.replace("Q cfg", invalid));
        assert!(f.resolved_unknowns.is_empty(), "{invalid}");
    }
}

#[test]
fn ambiguous_or_shadowed_modules_fail_closed() {
    for spec in [
        "mod _ (a b : Outer) where\n  pub P : Type 0\n  P = Ok b.c\nmod _ (a b : Outer) where\n  pub P : Type 0\n  P = Ok b.p.a",
        "mod _ (a : Outer) where\n  pub P : Outer → Type 0\n  P a = Ok a.c",
        "mod _ (a : Outer) where\n  mod _ (a : Outer) where\n    pub P : Type 0\n    P = Ok a.c",
        "mod Named (a b : Outer) where\n  pub P : Type 0\n  P = Ok b.c",
        "mod _ (a b : Outer) where\n  pub P : Type 0\n  P = Q × Ok b.c\n  pub Q : Type 0\n  Q = P",
        "mod _ (a b : Outer) where\n  pub P : Type 0\n  P = Ok b.c\n  P = Ok b.p",
    ] {
        assert!(check(CALL,spec).resolved_unknowns.is_empty(),"{spec}");
    }
}
#[test]
fn unresolved_local_capture_protects_its_record() {
    let f = check(
        CALL,
        "mod _ (a b : Outer) where
  privateCheck : Type 0
  privateCheck = Opaque b
  pub P : Type 0
  P = privateCheck × (a.c ≡ b.c)",
    );
    let m = &f.branches[0].fields;
    assert_eq!(m["x.new.c"], Preserved);
    assert_eq!(m["x.new.p.a"], Unknown);
}

#[test]
fn nested_guard_preserves_the_actual_argument_and_never_promotes_to_preserved() {
    let f = check(
        CALL,
        "pub Same : Pair → Pair → Type 0
Same a b = a ≡ b
mod _ (a b : Outer) where
  pub P : Type 0
  P = (a.c ≡ b.c) × (Ready a → Same a.p b.p)",
    );
    let b = &f.branches[0];
    assert_eq!(b.fields["x.new.c"], Preserved);
    for key in ["x.new.p.a", "x.new.p.b"] {
        assert_eq!(b.fields[key], Conditional);
        assert!(b.conditions[key].contains("Ready x.old"));
    }
    assert_eq!(f.resolved_unknowns["conditional"], 2);
}

#[test]
fn quantified_guards_and_multiple_conditions_stay_distinct() {
    let f = equation("((i : Index) → Valid old i → Ok new.p.a) × (Fits old → Ok new.p.a)");
    let b = &f.branches[0];
    assert_eq!(b.fields["x.new.p.a"], Conditional);
    let gs = &b.conditions["x.new.p.a"];
    assert!(gs.contains("(i : Index) → Valid x.old i"));
    assert!(gs.contains("Fits x.old"));
    assert_eq!(b.fields["x.new.p.b"], Unknown);
    assert_eq!(b.fields["x.new.c"], Unknown);
    assert!(equation("(new : Outer) → Valid old new → Ok new.p.a")
        .resolved_unknowns
        .is_empty());
}

#[test]
fn guarded_record_update_never_proves_the_unconditional_frame() {
    let f = equation("Ready old → new ≡ record old { c = 0 }");
    let b = &f.branches[0];
    assert_eq!(b.fields["x.new.p.a"], Conditional);
    assert_eq!(b.fields["x.new.c"], Unknown);
    let direct = equation("(Ready old → Ok new.c) × (new.c ≡ old.c)");
    assert_eq!(direct.branches[0].fields["x.new.c"], Preserved);
    assert!(direct.branches[0].conditions.is_empty());
}

#[test]
fn post_state_in_a_premise_is_never_a_guarantee() {
    let f = equation("new.c ≡ 0 → new.p.a ≡ old.p.a");
    let b = &f.branches[0];
    assert_eq!(b.fields["x.new.c"], Unknown);
    assert_eq!(b.fields["x.new.p.a"], Conditional);
    assert!(b.conditions["x.new.p.a"].contains("x.new.c ≡ 0"));
    for expr in [
        "Ready old → Opaque new",
        "Ready old → (Ok new.c ⊎ Other new)",
        "Ready old → (λ new. Ok new.c)",
    ] {
        assert!(equation(expr).resolved_unknowns.is_empty(), "{expr}");
    }
}

#[test]
fn conditional_contract_calls_and_explicit_outcomes_do_not_bleed() {
    let spec = "pub P : Outer → Type 0\nP t = Ok t.c\npub Q : Outer → Type 0\nQ t = Ok t.p.a";
    let f = check(
        "fn f(x:&mut Outer, n:u8) ensures { n < 4 → specs.P x.new } {}",
        spec,
    );
    assert_eq!(f.branches[0].fields["x.new.c"], Conditional);
    assert!(f.branches[0].conditions["x.new.c"].contains("n < 4"));
    let f=check("fn f(x:&mut Outer)->bool ensures { result ≡ true → specs.P x.new } ensures { result ≡ false → specs.Q x.new } {}",spec);
    for b in &f.branches {
        let yes = b.condition == "result ≡ true";
        assert_eq!(
            b.fields["x.new.c"],
            if yes { Mentioned } else { Unmentioned }
        );
        assert_eq!(
            b.fields["x.new.p.a"],
            if yes { Unmentioned } else { Mentioned }
        );
    }
}

#[test]
fn projected_selectors_in_guarded_and_unconditional_equalities() {
    let f = check(
        CALL,
        "pub pair : Outer → Pair
pair x = x.p
pub P : Outer → Outer → Type 0
P a b = ((pair a).a ≡ (pair b).a) × (Ready a → (pair b).b ≡ (pair a).b)",
    );
    let b = &f.branches[0];
    assert_eq!(b.fields["x.new.p.a"], Preserved);
    assert_eq!(b.fields["x.new.p.b"], Conditional);
}

#[test]
fn passing_an_explicit_leaf_still_counts_when_the_module_body_is_opaque() {
    let f = check(
        CALL,
        "mod _ (item : ℕ) where
  pub Each : ℕ → Type 0
  Each = All λ (x : ℕ). Valid item x
pub P : Outer → Outer → Type 0
P a b = Each b.p.a b.c",
    );
    let m = &f.branches[0].fields;
    assert_eq!(m["x.new.c"], Mentioned);
    assert_eq!(m["x.new.p.a"], Mentioned);
    assert_eq!(m["x.new.p.b"], Unmentioned);
}
#[test]
fn complex_arguments_keep_other_evidence_without_exposing_omissions() {
    let f = check(
        "fn f(x:&mut Outer) ensures { specs.P x.old x.new (Extra x.new) } {}",
        "pub P : Outer → Outer → Bool → Type 0\nP a b flag = (a.c ≡ b.c) × (flag → Ok b.p.a)",
    );
    let m = &f.branches[0].fields;
    assert_eq!(m["x.new.c"], Preserved);
    assert_eq!(m["x.new.p.a"], Unknown);
    assert_eq!(m["x.new.p.b"], Unknown);
}

#[test]
fn tuple_struct_reads_inside_a_module_keep_the_full_path() {
    let f=check("struct Point(u8); struct State { point:Point, count:u8 } fn f(x:&mut State) ensures { specs.P x.new } {}",
        "mod _ (it : State) where\n  pub P : Type 0\n  P = Valid it.point\npub Valid : Point → Type 0\nValid p = p.field-0 < 2");
    let fields = &f.branches[0].fields;
    assert_eq!(fields["x.new.point.field-0"], Mentioned);
    assert_eq!(fields["x.new.count"], Unmentioned);
}

#[test]
fn opaque_record_reads_are_not_extra_conditions_on_copied_children() {
    let f = equation("(Ready old → new.p ≡ old.p) × (Other old → Opaque new.p)");
    let b = &f.branches[0];
    for field in ["x.new.p.a", "x.new.p.b"] {
        assert_eq!(b.fields[field], Conditional);
        assert_eq!(b.conditions[field].len(), 1);
        assert!(b.conditions[field].contains("Ready x.old"));
    }
}

#[test]
fn opaque_input_callbacks_do_not_hide_independent_frame_conditions() {
    let f=check("fn f(x:&mut Outer) ensures { specs.P x.old x.new (λ _. None) } {}",
        "pub P : Outer → Outer → (ℕ → Option ℕ) → Type 0\nP a b callback = (a.c ≡ b.c) × Extra callback b");
    assert_eq!(f.branches[0].fields["x.new.c"], Preserved);
    assert_eq!(f.branches[0].fields["x.new.p.a"], Unknown);
}
