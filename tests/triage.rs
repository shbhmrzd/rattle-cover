use rattle_cover::{
    analyze,
    triage::{Reason::*, Tier::*},
    Evidence, Function,
};

fn one(source: &str) -> Function {
    let mut r = analyze(source).unwrap();
    assert!(r.skipped.is_empty(), "{:?}", r.skipped);
    assert_eq!(r.functions.len(), 1);
    r.functions.pop().unwrap()
}

#[test]
fn conditional_write_only_suggests_preserving_unused_siblings() {
    let f = one("struct Pair<K>{low:K,high:K,note:u8}
    impl<K> Pair<K> {
        fn raise(&mut self, high:K) where K: Drop, {
            if self.high.key() <= high.key() { self.high = high; }
        }
    }");
    let gaps = f.triage();
    assert_eq!(gaps.len(), 3);
    for g in gaps {
        assert!(!g.has_postcondition);
        assert_eq!(g.write_line, Some(4));
        assert_eq!(f.branches[0].fields[g.field], Evidence::Unmentioned);
        if g.field == "self.new.high" {
            assert_eq!((g.reason, g.tier), (DirectWrite, Review));
            assert!(g.suggestion.is_none());
        } else {
            assert_eq!((g.reason, g.tier), (SiblingWrite, Priority));
            assert_eq!(
                g.suggestion.unwrap(),
                format!(
                    "ensures {{ {} ≡ {} }}",
                    g.field,
                    g.field.replace(".new.", ".old.")
                )
            );
        }
    }
}

const PAIR: &str = "struct P{a:u8,b:u8}";

#[test]
fn assignment_hints_are_local_to_a_parameter_and_respect_read_fields() {
    let f = one(&format!(
        "{PAIR} fn clear(x:&mut P,y:&mut P)
        ensures {{ x.new.a ≡ 0 }} {{ x.a = 0; }}"
    ));
    let gaps = f.triage();
    assert_eq!(gaps.len(), 3);
    assert_eq!(gaps[0].field, "x.new.b");
    assert_eq!(
        gaps[0].suggestion.as_deref(),
        Some("ensures { x.new.b ≡ x.old.b }")
    );
    assert!(gaps[1..]
        .iter()
        .all(|g| g.reason == OtherOutput && g.write_line.is_none()));
    for body in [
        "x.a = x.b;",
        "x.a = 0; x.b = 1;",
        "x.a = 1; change(&mut x.b);",
    ] {
        let f = one(&format!("{PAIR} fn set(x:&mut P) {{ {body} }}"));
        assert!(f
            .triage()
            .iter()
            .all(|g| g.tier != Priority && g.suggestion.is_none()));
    }
}

#[test]
fn ambiguous_or_non_assignment_syntax_cannot_propose_preservation() {
    for body in [
        "x.a == 0",
        "match v { x.a => 1 }",
        "/* x.a = 0 */",
        r#"log("x.a = 0");"#,
        "x.a = 1; x.reset();",
        "x.a = 1; reset(x);",
        "x.a = 1; let y = &mut *x;",
        "let x = y; x.a = 1;",
        "x.a = 1; modify!();",
        "nested.x.a = 1;",
        "x.a += 1;",
        "x.a = 1; *x = next;",
    ] {
        let f = one(&format!("{PAIR} fn f(x:&mut P) {{ {body} }}"));
        let gaps = f.triage();
        assert_eq!(gaps.len(), 2);
        assert!(
            gaps.iter()
                .all(|g| g.tier == Backlog && g.write_line.is_none()),
            "{body}: {gaps:?}"
        );
    }
}

#[test]
fn distinct_guards_can_raise_priority_without_proposing_a_global_equality() {
    let f = one(include_str!("../examples/state.rt"));
    let gaps = f.triage();
    assert_eq!(gaps.len(), 1);
    assert_eq!((gaps[0].reason, gaps[0].tier), (OtherOutcome, Priority));
    assert_eq!(gaps[0].condition, "result ≡ false");
    assert_eq!(gaps[0].field, "self.new.owner");
    assert!(gaps[0].suggestion.is_none());
    assert!(one(include_str!("../examples/state_fixed.rt"))
        .triage()
        .is_empty());
    let f = one(&format!(
        "{PAIR} fn change(x:&mut P)->bool
        ensures {{result ≡ true → x.new.a ≡ 1}}
        ensures {{result ≡ false → x.new.a ≡ 0}} {{ x.a = 1; true }}"
    ));
    let gaps = f.triage();
    assert_eq!(gaps.len(), 2);
    assert!(gaps
        .iter()
        .all(|g| g.reason == SiblingWrite && g.suggestion.is_none()));
}

#[test]
fn independent_triples_never_imply_comparable_outcomes() {
    let f = one("fn assign(x:&mut u8)->u8
        spec { λ run. partial (λ _ _. any_effects) (λ _ _. ⊤) run
                           (λ _ x _. x.new ≡ x.old)
                     × total (λ _ _. no_effects) (λ _ _. ⊤) run
                           (λ _ _ result. result ≡ 4) } {}");
    let gaps = f.triage();
    assert_eq!(gaps.len(), 2);
    assert!(gaps
        .iter()
        .all(|g| g.has_postcondition && g.reason == OtherOutput));
}

#[test]
fn review_distinguishes_partial_references_from_unrelated_clauses() {
    for (source, reason) in [
        ("fn f()->(u8,u8) ensures { result.0 ≡ 1 } {}", PartialOutput),
        (
            "fn f()->impl Suit ensures {result-Suit.size ≡ 13} {}",
            TraitMember,
        ),
        ("fn f(x:u8)->u8 ensures { x ≡ 1 } {}", Postcondition),
        ("fn f(x:u8)->u8 requires { x ≡ 1 } {}", NoPostcondition),
    ] {
        let f = one(source);
        let gaps = f.triage();
        assert_eq!(gaps.len(), 1);
        assert_eq!(gaps[0].reason, reason);
        assert_eq!(gaps[0].has_postcondition, reason != NoPostcondition);
        assert!(gaps[0].suggestion.is_none());
    }
}

#[test]
fn unknown_model_projections_are_neither_gaps_nor_supporting_evidence() {
    let f = one("struct Total{a:u8,b:u8}
        impl Model for Total {ghost Value = { ℕ }; ghost Total = { λ a b. a + b };}
        struct Bill{total:Total,id:u8}
        fn bill()->Bill ensures { result.total.a ≡ 0 } {}");
    assert_eq!(f.branches[0].fields["result.total"], Evidence::Unknown);
    let gaps = f.triage();
    assert_eq!(gaps.len(), 1);
    assert_eq!(
        (gaps[0].field, gaps[0].reason),
        ("result.id", Postcondition)
    );
}

#[test]
fn custom_spec_does_not_get_an_ordinary_ensures_suggestion() {
    let f = one(&format!(
        "{PAIR} fn clear(x:&mut P)
        spec {{ λ run. total (λ _ _. no_effects) (λ _ _. ⊤) run (λ _ x _. x.new.a ≡ 0) }}
        {{ x.a = 0; }}"
    ));
    let gaps = f.triage();
    assert_eq!(gaps.len(), 1);
    assert_eq!(gaps[0].reason, SiblingWrite);
    assert!(gaps[0].has_postcondition);
    assert!(gaps[0].suggestion.is_none());
}

#[test]
fn non_return_clauses_do_not_lift_an_unspecified_result_out_of_the_backlog() {
    for clause in [
        "total_if { x ≡ 1 }",
        "canceled { x ≡ 1 }",
        "ghost n: { ℕ }",
        "panics_only_if { x ≡ 0 }",
    ] {
        let f = one(&format!("fn read(x:u8)->u8 {clause} {{ x }}"));
        let gaps = f.triage();
        assert_eq!(gaps.len(), 1);
        assert_eq!(gaps[0].reason, NoPostcondition);
        assert!(!gaps[0].has_postcondition);
    }
}
