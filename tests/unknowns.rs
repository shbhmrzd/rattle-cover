use rattle_cover::{
    analyze, analyze_files,
    diff::{Diff, Level},
    Evidence::*,
    Function,
};
use std::collections::BTreeMap;

fn one(src: &str) -> Function {
    let mut r = analyze(src).unwrap();
    assert!(r.skipped.is_empty(), "{:?}", r.skipped);
    assert_eq!(r.functions.len(), 1);
    r.functions.pop().unwrap()
}

#[test]
fn quantified_record_equality_only_covers_the_result() {
    for post in [
        "(alias : Row) → alias ≡ input → alias ≡ result",
        "(y : Row) → (input ≡ y) → (result ≡ y)",
    ] {
        let f = one(&format!(
            "struct Row{{a:u8,b:u8}} fn copy(input:Row,s:&mut u8)->Row ensures {{ {post} }} {{}}"
        ));
        let b = &f.branches[0];
        assert_eq!(b.fields["result.a"], Equality);
        assert_eq!(b.fields["result.b"], Equality);
        assert_eq!(b.fields["s.new"], Unmentioned);
    }
}

#[test]
fn quantified_predicate_is_a_reference_only() {
    let f = one("fn echo(a:bool)->bool ensures {(F : Bool → Type 1) → F a → F result} {}");
    assert_eq!(f.branches[0].fields["result"], Mentioned);
    for clause in [
        "(P : Bool → Type 0) → Q a → P result",
        "(P : Bool → Type 0) → P a → Q result",
        "(a : Bool → Type 0) → a a → a result",
    ] {
        let f = one(&format!("fn f(a:bool)->bool ensures {{ {clause} }} {{}}"));
        assert_eq!(f.branches[0].fields["result"], Unknown);
    }
}

#[test]
fn non_reflexive_extra_or_shadowed_quantifiers_stay_opaque() {
    for post in [
        "(y : Row) → y ≡ other → y ≡ result",
        "(y : Row) → y ≡ x → x ≡ result",
        "(y : Row) → y ≡ x → y ≡ result ⊎ ⊤",
        "(x : Row) → x ≡ x → x ≡ result",
        "(y : Row) → P y → y ≡ result",
        "(y : Row) → y ≡ x → flag → y ≡ result",
    ] {
        let f = one(&format!(
            "struct Row{{v:u8}} fn f(x:Row)->Row ensures {{ {post} }} {{}}"
        ));
        assert_eq!(f.branches[0].fields["result.v"], Unknown, "{post}");
    }
}

const PAIR: &str = "struct Pair{lo:u8,hi:u8}
fn sort(a:u8,b:u8)->Pair
    ensures { (a ≤ b → (result.lo ≡ a) × (result.hi ≡ b))
            × (b < a → (result.lo ≡ b) × (result.hi ≡ a)) } {}";

#[test]
fn two_comparisons_are_not_assumed_exhaustive() {
    let f = one(PAIR);
    assert_eq!(f.branches.len(), 1);
    let b = &f.branches[0];
    for field in ["result.lo", "result.hi"] {
        assert_eq!(b.fields[field], Conditional);
        let guards = &b.conditions[field];
        assert_eq!(guards.len(), 2);
        assert!(guards.contains("a ≤ b") && guards.contains("b < a"));
    }
}

#[test]
fn removing_one_conditional_mapping_is_a_regression() {
    let mut d = Diff::default();
    let new = PAIR.replace("(result.lo ≡ b) × ", "");
    d.compare("s.rt", &analyze(PAIR).unwrap(), &analyze(&new).unwrap())
        .unwrap();
    assert_eq!(d.findings.len(), 1);
    assert_eq!(d.findings[0].level, Level::Regression);
    assert_eq!(d.findings[0].field.as_deref(), Some("result.lo"));
    assert_eq!(
        d.findings[0].condition.as_deref(),
        Some("all returns / removed b < a")
    );
}

#[test]
fn conditional_writes_never_promise_unconditional_preservation() {
    let src = "fn edit(flag:bool, n:&mut u8) ensures { specs.keep flag → n.new ≡ n.old } {}";
    let f = one(src);
    assert_eq!(f.branches[0].fields["n.new"], Conditional);
    assert!(f.branches[0].conditions["n.new"].contains("specs.keep flag"));
    let unconditional = src.replace("specs.keep flag → ", "");
    let mut d = Diff::default();
    d.compare(
        "x.rt",
        &analyze(&unconditional).unwrap(),
        &analyze(src).unwrap(),
    )
    .unwrap();
    assert_eq!(d.summary.regressions, 1);
    let both = src.replace("{}", "ensures { n.new ≡ n.old } {}");
    let f = one(&both);
    assert_eq!(f.branches[0].fields["n.new"], Preserved);
    assert!(f.branches[0].conditions.is_empty());
}

#[test]
fn input_conditions_cannot_use_outputs_or_hide_unsupported_forms() {
    for post in [
        "specs.ok result → result ≡ x",
        "specs.ok x → result ≡ x ⊎ ⊤",
        "specs.ok x → specs.next x → result ≡ x",
        "specs.ok x → result ≡ n.new",
        "specs.ok n.new → result ≡ x",
        "specs.ok x → specs.valid result",
        "specs.ok x → result ≡ x ×",
    ] {
        let f = one(&format!(
            "fn f(x:u8,n:&mut u8)->u8 ensures {{ {post} }} {{}}"
        ));
        assert_eq!(f.branches[0].fields["result"], Unknown, "{post}");
    }
}

const LIB: &str = "struct Sample{z:u8, a:u8}
fn item()->Sample ensures {specs.size result ≡ 1} {}";
const DEF: &str = "pub size : Sample → ℕ
size (make _ items) = length items + 1";

fn resolved(lib: &str, helper: &str) -> Function {
    let mut r = analyze_files(&BTreeMap::from([
        ("pkg/src/lib.rt".into(), lib.into()),
        ("pkg/specs/Lib.antt".into(), helper.into()),
    ]))
    .unwrap();
    assert_eq!(r.len(), 1);
    r.get_mut("pkg/src/lib.rt")
        .unwrap()
        .functions
        .pop()
        .unwrap()
}

#[test]
fn helper_maps_by_declaration_order_and_preserves_an_independent_equality() {
    let f = resolved(LIB, DEF);
    let b = &f.branches[0];
    assert_eq!(b.fields["result.z"], Unmentioned);
    assert_eq!(b.fields["result.a"], Mentioned);
    assert_eq!(f.spec_helper.as_ref().unwrap().line, 2);
    let json = serde_json::to_string(&f).unwrap();
    assert!(!json.contains("length"));
    let stronger = resolved(&LIB.replace("{}", "ensures {result.z ≡ 0} {}"), DEF);
    assert_eq!(stronger.branches[0].fields["result.z"], Equality);
    assert_eq!(stronger.branches[0].fields["result.a"], Mentioned);
}

#[test]
fn absent_ambiguous_or_unsupported_helpers_never_suppress_unknowns() {
    for helper in [
        "".to_owned(),
        format!("{DEF}\n{DEF}"),
        format!("{DEF}\nsize other = 0"),
        format!("{DEF}\n    + other"),
        format!("-- {DEF}"),
        DEF.replace("Sample", "Other"),
        DEF.replace("make _", "make"),
        DEF.replace("make _", "make named"),
        DEF.replace("make _", "make items"),
        DEF.replace("length items", "λ items. items"),
        DEF.replace("make", "other"),
        DEF.replace("length items", "length things"),
        DEF.replace("length items", "(items"),
    ] {
        let f = resolved(LIB, &helper);
        assert!(f.spec_helper.is_none(), "{helper}");
        assert!(
            f.branches[0].fields.values().all(|v| *v == Unknown),
            "{helper}"
        );
    }
}

#[test]
fn unrelated_crates_or_other_postconditions_do_not_lend_evidence() {
    let r = analyze_files(&BTreeMap::from([
        ("a/src/lib.rt".into(), LIB.into()),
        ("b/src/lib.rt".into(), LIB.into()),
        ("a/specs/Lib.antt".into(), DEF.into()),
    ]))
    .unwrap();
    assert!(r["a/src/lib.rt"].functions[0].spec_helper.is_some());
    assert!(r["b/src/lib.rt"].functions[0].spec_helper.is_none());
    let f = resolved(&LIB.replace("{}", "ensures {specs.other result} {}"), DEF);
    assert!(f.branches[0].fields.values().all(|v| *v == Unknown));
}

#[test]
fn helper_does_not_guess_inside_nested_records_or_models() {
    let nested = LIB.replace(
        "struct Sample{z:u8",
        "struct Inner{n:u8} struct Sample{z:Inner",
    );
    let f = resolved(&nested, DEF);
    assert!(f.spec_helper.is_none());
    assert_eq!(f.branches[0].fields["result.z.n"], Unknown);
    let modeled = format!(
        "{LIB} impl Model for Sample {{ghost Value = {{ ℕ }}; ghost Sample = {{ λ z a. a }}; }}"
    );
    let f = resolved(&modeled, DEF);
    assert!(f.spec_helper.is_none());
    assert_eq!(f.branches[0].fields["result"], Mentioned);
}

#[test]
fn common_guard_scopes_over_both_fields() {
    let f = one("struct Span{lo:u8,hi:u8} fn make(x:u8)->Span
               ensures {x < 9 → (result.lo ≡ x) × (result.hi ≡ 9)} {}");
    let b = &f.branches[0];
    assert_eq!(b.conditions.len(), 2);
    assert!(b.fields.values().all(|e| *e == Conditional));
}

#[test]
fn stronger_evidence_wins_without_retaining_stale_conditions() {
    let f = one("struct Span{lo:u8,hi:u8} fn make(x:u8)->Span
               ensures {x < 9 → result.lo ≡ x}
               ensures {result.hi ≡ 0 → result.lo ≡ 0}
               ensures {result.hi ≡ 1 → result.hi ≡ 1} {}");
    assert_eq!(f.branches.len(), 2);
    assert_eq!(f.branches[0].fields["result.lo"], Equality);
    assert!(f.branches[0].conditions.is_empty());
    assert_eq!(f.branches[1].fields["result.lo"], Conditional);
    assert!(f.branches[1].conditions["result.lo"].contains("x < 9"));
}
