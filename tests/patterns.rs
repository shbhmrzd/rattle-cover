use rattle_cover::{analyze_files, Evidence::*, Function};
use std::collections::BTreeMap;

const PATTERN: &str = "pub Change : Pair → Pair → Option Value → Type 0
Change before after Option.none = after ≡ before
Change before after (Option.some v) = after.b ≡ v";

fn check(spec: &str, call: &str) -> Function {
    let src=format!("pub struct Pair {{ a:u8, b:u8 }} fn update(x:&mut Pair, opt:Option<u8>, r:Result<Pair,u8>, flag:bool, action:Action) ensures {{ {call} }} {{}}");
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
fn symbolic_constructor_never_promotes_a_conditional_copy() {
    let f = check(PATTERN, "specs.Change x.old x.new opt");
    let b = &f.branches[0];
    assert_eq!(b.fields["x.new.a"], Conditional);
    assert_eq!(b.fields["x.new.b"], Conditional);
    assert_eq!(b.conditions["x.new.a"].len(), 1);
    assert!(b.conditions["x.new.a"].contains("opt matches Option.none"));
    assert!(b.conditions["x.new.b"].contains("opt matches Option.some"));
    assert_eq!(b.conditions["x.new.b"].len(), 2);
}

#[test]
fn known_constructor_passes_its_real_payload_and_skips_the_other_arm() {
    let spec = "pub Change : Pair → Result Pair E → Type 0
Change old (Ok target) = target.a ≡ old.a
Change old (Err e) = NotUsed e";
    let f = check(spec, "specs.Change x.old (Ok x.new)");
    let b = &f.branches[0];
    assert_eq!(b.fields["x.new.a"], Preserved);
    assert_eq!(b.fields["x.new.b"], Unknown);
    assert!(b.conditions.is_empty());
    assert!(!serde_json::to_string(&f).unwrap().contains("#case"));
    let f = check(PATTERN, "specs.Change x.old x.new Option.none");
    assert!(f.branches[0].fields.values().all(|v| *v == Preserved));
}

#[test]
fn nested_match_rebinds_parameters_and_keeps_the_payload_guard() {
    let spec = "pub Act : Pair → Result Pair E → Type 0
Act state (Ok item) = Ready item.a → state.b ≡ item.b
Act state (Err _) = Unit
pub Run : Pair → Result Pair E → Type 0
Run to it = Enabled to.a → Act to it";
    let f = check(spec, "specs.Run x.new r");
    let b = &f.branches[0];
    assert_eq!(b.fields["x.new.a"], Unknown);
    assert_eq!(b.fields["x.new.b"], Conditional);
    assert!(b.conditions["x.new.b"]
        .contains("Enabled x.new.a → r matches Ok → Ready payload(r, Ok, 0).a"));
}

#[test]
fn case_payload_can_reach_a_lambda_through_an_existing_dispatcher() {
    let spec = "pub Choose : Result Pair E → (Pair → Type 0) → (E → Type 0) → Type 0
Choose (Ok x) P _ = P x
Choose (Err e) _ Q = Q e";
    let f = check(
        spec,
        "specs.Choose (Ok x.new) (λ v. v.b ≡ x.old.b) (λ e. Bad e)",
    );
    assert_eq!(f.branches[0].fields["x.new.b"], Preserved);
    assert_eq!(f.branches[0].fields["x.new.a"], Unknown);
}

#[test]
fn custom_cases_bind_in_each_equation_and_capture_module_parameters() {
    let spec = "mod _ (s : Pair) where
  pub Step : Action → Type 0
  Step (Action.Copy a b) = Valid a b s.a
  Step Action.Skip = Unit
  Step (Action.Set b) = s.b ≡ b";
    let f = check(spec, "specs.Step x.new action");
    let b = &f.branches[0];
    assert!(b.conditions["x.new.a"].contains("action matches Action.Copy"));
    assert!(b.conditions["x.new.b"].contains("action matches Action.Set"));
}

#[test]
fn inline_eliminator_respects_the_active_arm() {
    let spec = "pub Inline : Pair → Bool → Type 0
Inline p flag = elim flag [ true ↦ Good p.a | false ↦ Good p.b ]";
    let f = check(spec, "specs.Inline x.new flag");
    assert!(f.branches[0].conditions["x.new.a"].contains("flag matches true"));
    assert!(f.branches[0].conditions["x.new.b"].contains("flag matches false"));
    let f = check(spec, "specs.Inline x.new true");
    assert_eq!(f.branches[0].fields["x.new.a"], Mentioned);
    assert_eq!(f.branches[0].fields["x.new.b"], Unmentioned);
}

#[test]
fn ambiguous_inconsistent_or_shadowed_patterns_are_opaque() {
    for bad in [
        "(Option.some after)",
        "(Option.some v v)",
        "Option.none",
        "(Result.Ok v)",
        "_",
        "(Option.some (Nested v))",
        "(Option.some)",
        "Option.some",
        "v",
    ] {
        let spec = PATTERN.replace("(Option.some v)", bad);
        let f = check(&spec, "specs.Change x.old x.new opt");
        assert!(f.resolved_unknowns.is_empty(), "{bad}");
    }
    let f = check(
        &PATTERN.replace(
            "Change before after (Option.some v)",
            "Change (Option.some v) after before",
        ),
        "specs.Change x.old x.new opt",
    );
    assert!(f.resolved_unknowns.is_empty());
}
