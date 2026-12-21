use rattle_cover::{analyze_bazel_files, analyze_files, Evidence::*, Function};
use std::collections::BTreeMap;

const RECORD: &str = "pub struct Pair { a:u8, b:u8 }";
const RUN: &str = "abbrev pub Run : (Pair → Type 0) → Pair → Type 0
Run P x = P x";
fn check(spec: &str, call: &str) -> Function {
    let src = format!(
        "{RECORD} fn f(x:&mut Pair, r:Result<u8,u8>, opt:Option<u8>) ensures {{ {call} }} {{}}"
    );
    let files = BTreeMap::from([
        ("src/lib.rt".into(), src),
        ("specs/Lib.antt".into(), spec.into()),
    ]);
    analyze_files(&files)
        .unwrap()
        .remove("src/lib.rt")
        .unwrap()
        .functions
        .remove(0)
}
#[test]
fn applied_lambdas_bind_paths_and_capture_input_values() {
    for binder in ["v", "(v : Pair)"] {
        let f = check(RUN, &format!("specs.Run (λ {binder}. v.a ≡ x.old.a) x.new"));
        let m = &f.branches[0].fields;
        assert_eq!(m["x.new.a"], Preserved);
        assert_eq!(m["x.new.b"], Unmentioned);
        assert_eq!(f.predicates[0].name, "Run");
    }
}
#[test]
fn curried_lambdas_and_record_parameters() {
    let spec = "pub record Pairwise (s t : Pair) (P : Pair → Pair → Type 0) : Type 0 where
  pub bound : P s t";
    for params in ["λ before after.", "λ before. λ after."] {
        let f = check(
            spec,
            &format!("specs.Pairwise x.old x.new {params} after.b ≡ before.b"),
        );
        assert_eq!(f.branches[0].fields["x.new.b"], Preserved);
    }
}

#[test]
fn partial_named_callbacks_are_applied_in_the_defining_module() {
    let spec = format!(
        "{RUN}
pub Kept : Pair → Pair → Type 0
Kept before after = before.a ≡ after.a
pub Through : (P : Pair → Type 0) → Pair → Type 0
Through P item = Run P item"
    );
    let f = check(&spec, "specs.Through (specs.Kept x.old) x.new");
    assert_eq!(f.predicates.len(), 3);
    assert_eq!(f.branches[0].fields["x.new.a"], Preserved);
    assert_eq!(f.branches[0].fields["x.new.b"], Unmentioned);
}

#[test]
fn nested_callback_guards_use_the_concrete_input() {
    let spec = format!(
        "{RUN}
pub When : Pair → Pair → Type 0
When old new = Ready old → Run (λ t. t.a ≡ old.a) new"
    );
    let f = check(&spec, "specs.When x.old x.new");
    let b = &f.branches[0];
    assert_eq!(b.fields["x.new.a"], Conditional);
    assert!(b.conditions["x.new.a"].contains("Ready x.old"));
    assert_eq!(b.fields["x.new.b"], Unknown);
    assert!(!serde_json::to_string(&f).unwrap().contains("#fn"));
}

#[test]
fn lambda_can_invoke_a_local_named_predicate() {
    let spec = format!(
        "{RUN}
pub Valid : Pair → Type 0
Valid p = Ok p.a"
    );
    let f = check(&spec, "specs.Run (λ t. specs.Valid t) x.new");
    assert_eq!(f.branches[0].fields["x.new.a"], Mentioned);
    assert_eq!(f.branches[0].fields["x.new.b"], Unmentioned);
}
#[test]
fn invoking_a_captured_callback_never_uses_the_callee_imports() {
    let files=BTreeMap::from([
        ("app/BUILD.bazel".into(),"rattle_library(name='app',deps=['//other'])".into()),
        ("app/src/lib.rt".into(),format!("{RECORD} ghost {{ from Rattle.other.specs use Run }}; fn f(x:&mut Pair) ensures {{ Run (λ z. specs.Valid z) x.new }} {{}}")),
        ("app/specs/Lib.antt".into(),"pub Valid : Pair → Type 0\nValid s = Good s.a".into()),
        ("other/BUILD.bazel".into(),"rattle_library(name='other')".into()),
        ("other/src/lib.rt".into(),RECORD.into()),
        ("other/specs/Lib.antt".into(),format!("{RUN}\npub Valid : Pair → Type 0\nValid s = Good s.b")),
    ]);
    let f = analyze_bazel_files(&files)
        .unwrap()
        .remove("app/src/lib.rt")
        .unwrap()
        .functions
        .remove(0);
    assert_eq!(f.branches[0].fields["x.new.a"], Mentioned);
    assert_eq!(f.branches[0].fields["x.new.b"], Unmentioned);
}
#[test]
fn a_callback_in_a_premise_or_an_opaque_term_is_not_a_guarantee() {
    for rhs in [
        "P x → True",
        "Unknown P x",
        "P x ⊎ Outside x",
        "λ x. P x",
        "P x x",
        "True",
        "Run P x",
    ] {
        let f = check(
            &RUN.replace("= P x", &format!("= {rhs}")),
            "specs.Run (λ p. p.a ≡ x.old.a) x.new",
        );
        assert!(f.resolved_unknowns.is_empty(), "{rhs} {:?}", f.branches);
    }
}

#[test]
fn malformed_shadowed_and_wrong_arity_lambdas_do_not_capture() {
    for param in [
        "λ x. x.a ≡ x.b",
        "λ t t. t.a ≡ t.b",
        "λ a b. a.a ≡ b.a",
        "λ . True",
        "λ t.",
    ] {
        let f = check(RUN, &format!("specs.Run ({param}) x.new"));
        assert!(f.resolved_unknowns.is_empty(), "{param}");
    }
    let f = check(
        &RUN.replace("(Pair → Type 0)", "(Pair → Bool)"),
        "specs.Run (λ z. z.a ≡ x.old.a) x.new",
    );
    assert!(f.resolved_unknowns.is_empty());
}

const CASES: &str = "mod _ {l} {T E : Type 0} where
  abbrev pub Choose : Result T E → (Pass : T → Type l) (Fail : E → Type l) → Type l
  Choose (Ok y) P _ = P y
  Choose (Err e) _ Q = Q e
  pub IfOk : Result T E → (T → Type l) → Type l
  IfOk t F = Choose t F λ _. Unit {l}
  pub OnOk : Result T E → Type l → Type l
  OnOk t X = IfOk t λ _. X";
#[test]
fn result_callbacks_are_conditional_and_record_the_choice() {
    let spec = format!(
        "{CASES}
pub Keep : Pair → Pair → Type 0
Keep s t = s.a ≡ t.a"
    );
    for call in [
        "specs.IfOk r (λ it. specs.Keep x.old x.new)",
        "specs.OnOk r (specs.Keep x.old x.new)",
    ] {
        let f = check(&spec, call);
        let b = &f.branches[0];
        assert_eq!(b.fields["x.new.a"], Conditional, "{call}");
        assert!(b.conditions["x.new.a"].contains("r matches Ok"));
        assert_eq!(b.fields["x.new.b"], Unknown);
        assert!(f.predicates.iter().any(|p| p.name == "Choose"));
    }
}
#[test]
fn unrecognized_dispatch_equations_stay_opaque() {
    for invalid in [
        "Choose (Ok e) _ Q = Q e",
        "Choose (Err e) _ Q = Q y",
        "Choose (Err e) _ Q = P e",
        "Choose (Err e) _ Q = Something",
    ] {
        let f = check(
            &CASES.replace("Choose (Err e) _ Q = Q e", invalid),
            "specs.IfOk r (λ p. x.new.a ≡ x.old.a)",
        );
        assert!(f.resolved_unknowns.is_empty());
    }
}
#[test]
fn only_explicit_public_reexports_can_forward_callbacks() {
    let mut files = BTreeMap::from([
        ("BUILD.bazel".into(), "rattle_library(name='demo')".into()),
        (
            "src/lib.rt".into(),
            format!(
                "{RECORD} fn f(x:&mut Pair) ensures {{ specs.Check (λ t. Good t.b) x.new }} {{}}"
            ),
        ),
        (
            "specs/Lib.antt".into(),
            "pub mod Step\npub from Rattle.demo.specs.Step use Run as Check".into(),
        ),
        ("specs/Step.antt".into(), RUN.into()),
    ]);
    let evidence = |files: &_| {
        analyze_bazel_files(files).unwrap()["src/lib.rt"].functions[0].branches[0].fields["x.new.b"]
    };
    assert_eq!(evidence(&files), Mentioned);
    files.insert(
        "specs/Lib.antt".into(),
        "pub mod Step\nfrom Rattle.demo.specs.Step use Run as Check".into(),
    );
    assert_eq!(evidence(&files), Unknown);
    files.insert(
        "specs/Lib.antt".into(),
        "pub mod Step\npub from Rattle.demo.specs.Step use Run as Check".into(),
    );
    files.insert(
        "specs/Step.antt".into(),
        "pub from Rattle.demo.specs use Check as Run".into(),
    );
    assert_eq!(evidence(&files), Unknown);
}

#[test]
fn imported_logic_requires_a_declared_matching_library_and_its_source() {
    let mut files=BTreeMap::from([
        ("app/BUILD.bazel".into(),"rattle_library(name='app',logic='//compiler:logic')".into()),
        ("app/src/lib.rt".into(),format!("{RECORD} ghost {{ from RattleLemmas.Results use IfOk as Success }}; fn f(x:&mut Pair)->Result<u8,u8> ensures {{ Success result λ it. specs.Keep x.old x.new }} {{}}")),
        ("app/specs/Lib.antt".into(),"pub Keep : Pair → Pair → Type 0\nKeep s t = s.a ≡ t.a".into()),
        ("compiler/BUILD.bazel".into(),"rattle_logic(name='logic',libraries={'//compiler/lemmas':'RattleLemmas'})".into()),
        ("compiler/lemmas/src/Lib.antt".into(),"pub mod Results".into()),
        ("compiler/lemmas/src/Results.antt".into(),CASES.into()),
    ]);
    let get = |files: &_| {
        analyze_bazel_files(files).unwrap()["app/src/lib.rt"].functions[0].branches[0].fields
            ["x.new.a"]
    };
    assert_eq!(get(&files), Conditional);
    for item in [
        "compiler/BUILD.bazel",
        "compiler/lemmas/src/Lib.antt",
        "compiler/lemmas/src/Results.antt",
    ] {
        let mut incomplete = files.clone();
        incomplete.remove(item);
        assert_eq!(get(&incomplete), Unknown);
    }
    for rule in [
        "rattle_library(name='app',logic='//compiler:logic',logic='//compiler:logic')",
        "rattle_library(name='app',logic=LOGIC)",
        "rattle_library(name='app',logic='//compiler:other')",
    ] {
        let mut invalid = files.clone();
        invalid.insert("app/BUILD.bazel".into(), rule.into());
        assert_eq!(get(&invalid), Unknown);
    }
    files.insert("compiler/MODULE.bazel".into(), String::new());
    assert_eq!(get(&files), Unknown);
}

#[test]
fn option_arms_keep_distinct_conditions_and_payloads_opaque() {
    let spec = "pub Opt : Option T → Type 0 → (T → Type 0) → Type 0
Opt none No _ = No
Opt (some it) _ Yes = Yes it
pub Keep : Pair → Pair → Type 0
Keep a b = b.a ≡ a.a";
    let f = check(
        spec,
        "specs.Opt opt (specs.Keep x.old x.new) (λ v. x.new.b ≡ v)",
    );
    let b = &f.branches[0];
    for (path, cond) in [
        ("x.new.a", "opt matches none"),
        ("x.new.b", "opt matches some"),
    ] {
        assert_eq!(b.fields[path], Conditional);
        assert_eq!(b.conditions[path].len(), 1);
        assert!(b.conditions[path].contains(cond));
    }
    assert!(!serde_json::to_string(&f).unwrap().contains("#payload"));
}

#[test]
fn nested_opaque_callback_protects_the_captured_leaf() {
    let spec = "pub Hidden : (Pair → Type 0) → Pair → Type 0
Hidden F p = Other F p
pub Check : Pair → Pair → Type 0
Check a b = (b.a ≡ a.a) × Hidden (λ t. Good b.b t) a";
    let f = check(spec, "specs.Check x.old x.new");
    assert_eq!(f.branches[0].fields["x.new.a"], Preserved);
    assert_eq!(f.branches[0].fields["x.new.b"], Unknown);
}

#[test]
fn recursion_does_not_leak_partial_reads_or_discard_sibling_evidence() {
    let spec = "pub Loop : Pair → Type 0
Loop p = Good p.b × Loop p
pub Check : Pair → Pair → Type 0
Check a b = b.a ≡ a.a";
    for call in [
        "specs.Loop x.new × specs.Check x.old x.new",
        "specs.Check x.old x.new × specs.Loop x.new",
    ] {
        let f = check(spec, call);
        assert_eq!(f.branches[0].fields["x.new.a"], Preserved);
        assert_eq!(f.branches[0].fields["x.new.b"], Unknown);
        assert_eq!(f.predicates.len(), 1);
    }
}

#[test]
fn negative_premises_guard_a_forwarded_fact() {
    let spec = "pub Unless : Pair → Type 0 → Type 0
Unless p Fact = ¬ (p.a ≡ 0) → Fact
pub Test : Pair → Pair → Type 0
Test a b = Unless a (b.b ≡ a.b)";
    let f = check(spec, "specs.Test x.old x.new");
    let b = &f.branches[0];
    assert_eq!(b.fields["x.new.b"], Conditional);
    assert!(b.conditions["x.new.b"].contains("¬ (x.old.a ≡ 0)"));
}

#[test]
fn old_state_only_callback_leaves_independent_omissions_visible() {
    let spec = format!("{CASES}\npub Keeps : Pair → Pair → Type 0\nKeeps a b = b.a ≡ a.a");
    let f = check(
        &spec,
        "specs.Keeps x.old x.new × specs.IfOk r (λ it. (table : _) → Test table x.old it)",
    );
    assert_eq!(f.branches[0].fields["x.new.a"], Preserved);
    assert_eq!(f.branches[0].fields["x.new.b"], Unmentioned);
}

#[test]
fn an_opaque_choice_on_the_right_keeps_the_explicit_left_side() {
    let spec = "pub Use : Pair → Pair → Type 0
Use before after = after.a ≡ elim before.b [ zero ↦ before.a | _ ↦ before.b ]";
    let f = check(spec, "specs.Use x.old x.new");
    assert_eq!(f.branches[0].fields["x.new.a"], Mentioned);
    assert_eq!(f.branches[0].fields["x.new.b"], Unmentioned);
}
