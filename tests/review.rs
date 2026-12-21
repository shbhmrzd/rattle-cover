use rattle_cover::{
    analyze,
    review::{Signal::*, Status::*},
    Evidence, Function,
};

fn function(src: &str) -> Function {
    let mut review = analyze(src).unwrap();
    assert!(review.skipped.is_empty(), "{:?}", review.skipped);
    assert_eq!(review.functions.len(), 1);
    review.functions.pop().unwrap()
}

fn stays_open(src: &str, field: &str) {
    let f = function(src);
    let g = f.triage().into_iter().find(|g| g.field == field).unwrap();
    assert_eq!(g.assessment.unwrap().status, Open, "{src}");
    assert!(g.suggestion.is_none());
}

const UPDATE: &str = "trait Rank { fn rank(&self)->u8; }
    struct Bin<T>{best:T,code:u8}
    impl<T:Rank> Bin<T> {
        fn insert(&mut self, next:T){
            if self.best.rank() <= next.rank() { self.best = next; }
        }
    }";

#[test]
fn guarded_replacement_is_not_unconditional_preservation() {
    let f = function(UPDATE);
    let gaps = f.triage();
    assert_eq!(gaps.len(), 2);
    let a = gaps[0].assessment.unwrap();
    assert_eq!(
        (a.status, a.signal, a.source_line),
        (Candidate, GuardedUpdate, Some(5))
    );
    assert_eq!(
        gaps[0].suggestion.as_deref(),
        Some("ensures { (self.new.best ≡ self.old.best) ⊎ (self.new.best ≡ next) }")
    );
    assert!(gaps[1].assessment.is_none());
    assert_eq!(
        gaps[1].suggestion.as_deref(),
        Some("ensures { self.new.code ≡ self.old.code }")
    );
}

#[test]
fn conditional_with_extra_effects_or_unrelated_methods_stays_open() {
    for code in [
        UPDATE.replace("T:Rank", "T:Missing"),
        UPDATE.replace("rank(&self)", "rank(&mut self)"),
        UPDATE.replace("self.best = next;", "self.best = next; log();"),
        UPDATE.replace("self.best = next;", "self.best = other();"),
        UPDATE.replace("next.rank()", "next.order()"),
        UPDATE.replace("next; }", "next; } else { self.best = next; }"),
    ] {
        stays_open(&code, "self.new.best");
    }
}

#[test]
fn exact_disjunction_is_a_mention_in_both_orders() {
    for choice in [
        "(b.new.x ≡ b.old.x) ⊎ (b.new.x ≡ v)",
        "(b.new.x ≡ v) ⊎ (b.new.x ≡ b.old.x)",
    ] {
        let f = function(&format!(
            "struct B{{x:u8}} fn put(b:&mut B,v:u8) ensures {{ {choice} }} {{}}"
        ));
        assert_eq!(f.branches[0].fields["b.new.x"], Evidence::Mentioned);
        assert!(f.triage().is_empty());
    }
}

#[test]
fn unrelated_or_incomplete_alternatives_are_still_opaque() {
    for choice in [
        "(b.new.x ≡ b.old.x) ⊎ (b.new.y ≡ v)",
        "(b.new.x ≡ b.old.y) ⊎ (b.new.x ≡ v)",
        "(b.new.x ≡ b.old.x) ⊎ (b.new.x ≡ result)",
        "(b.new.x ≡ b.old.x) ⊎ (b.new.x ≡ v) ⊎ ⊤",
        "(b.new.x ≡ b.old.x) ⊎ ⊤",
        "ok → (b.new.x ≡ b.old.x) ⊎ (b.new.x ≡ v)",
    ] {
        let f = function(&format!(
            "struct B{{x:u8,y:u8}} fn put(b:&mut B,v:u8)->u8 ensures {{ {choice} }} {{}}"
        ));
        assert_eq!(
            f.branches[0].fields["b.new.x"],
            Evidence::Unknown,
            "{choice}"
        );
    }
}

const DIRECT: &str = "struct Item{code:u8}
    struct Wrap{left:Item,right:Item}
    fn repeat(v:Item)->Wrap ensures {result.right ≡ v}
    { Wrap { left:v,right:v } }";

#[test]
fn constructor_can_propose_a_parent_equality_for_one_leaf() {
    let f = function(DIRECT);
    let gaps = f.triage();
    assert_eq!(gaps.len(), 1);
    assert_eq!(gaps[0].field, "result.left.code");
    assert_eq!(gaps[0].assessment.unwrap().signal, ReturnedInput);
    assert_eq!(
        gaps[0].suggestion.as_deref(),
        Some("ensures { result.left ≡ v }")
    );
}

#[test]
fn constructors_reject_unrelated_expressions_multiple_leaves_and_shadowing() {
    for code in [
        DIRECT.replace("code:u8", "code:u8,id:u8"),
        DIRECT.replace("left:v", "left:other(v)"),
        DIRECT.replace("{ Wrap", "{ let v = other(v); Wrap"),
        DIRECT.replace("v:Item", "v:&Item"),
    ] {
        stays_open(&code, "result.left.code");
    }
}

const CLONE: &str = "struct Counters{tag:u8,count:u32}
    impl Clone for Counters {
        ghost is_clone = { λ x y. y.tag ≡ x.tag };
        fn clone(&self)->Self { Self{tag:self.tag,
            count:0} }
    }
    #[derive(Clone)]
    pub struct Container { info:Counters, version:u64 }
    fn snapshot(c:&Container)->Container ensures {result.info.tag ≡ c.now.info.tag} { c.clone() }";

#[test]
fn primitive_copy_and_nested_custom_reset_have_different_advice() {
    let f = function(CLONE);
    let gaps = f.triage();
    assert_eq!(gaps.len(), 2);
    let a = gaps[0].assessment.unwrap();
    assert_eq!(
        (a.status, a.signal, a.source_line),
        (Explained, CustomCloneReset, Some(5))
    );
    assert!(gaps[0].suggestion.is_none());
    let b = gaps[1].assessment.unwrap();
    assert_eq!(
        (b.status, b.signal, b.source_line),
        (Candidate, DerivedCopy, Some(8))
    );
    assert_eq!(
        gaps[1].suggestion.as_deref(),
        Some("ensures { result.version ≡ c.now.version }")
    );
}

#[test]
fn changed_clone_relation_or_body_reopens_the_question() {
    for code in [
        CLONE.replace("count:0", "count:self.count"),
        CLONE.replace("y.tag ≡ x.tag", "y.count ≡ x.count"),
        CLONE.replace("y.tag ≡ x.tag", "(y.tag ≡ x.tag) × (y.count ≡ 0)"),
        CLONE.replace("impl Clone for Counters", "impl Foreign for Counters"),
    ] {
        stays_open(&code, "result.info.count");
    }
}

#[test]
fn no_copy_advice_on_ambiguous_or_non_derived_clones() {
    for code in [
        CLONE.replace("#[derive(Clone)]", "/* #[derive(Clone)] */"),
        CLONE.replace("c.clone()", "mutate(c.clone())"),
        format!("use custom::Clone; {CLONE}"),
        format!("use custom::*; {CLONE}"),
        format!("{CLONE} impl Container {{ fn clone(&self)->Self {{}} }}"),
    ] {
        let scan = analyze(&code).unwrap();
        let f = scan
            .functions
            .iter()
            .find(|f| f.name == "snapshot")
            .unwrap();
        assert_eq!(f.triage().len(), 2);
        for gap in f.triage() {
            assert_eq!(gap.assessment.unwrap().status, Open, "{code}");
            assert!(gap.suggestion.is_none());
        }
    }
}

const TRAIT: &str = "trait Deck{ghost length:{ℕ}; fn count()->u8;}
    fn make()->impl Deck ensures {result-Deck.length ≡ 5} {}";

#[test]
fn associated_constant_explains_a_gap_without_covering_the_instance() {
    let f = function(TRAIT);
    assert_eq!(f.branches[0].fields["result"], Evidence::Unmentioned);
    let gaps = f.triage();
    let a = gaps[0].assessment.unwrap();
    assert_eq!(
        (a.status, a.signal, a.source_line),
        (Explained, AssociatedConstant, Some(1))
    );
    assert!(gaps[0].suggestion.is_none());
}

#[test]
fn a_trait_member_name_alone_is_insufficient() {
    for code in [
        TRAIT.replace("count()", "count(&self)"),
        TRAIT.replace("count()", "count(v:Self)"),
        TRAIT.replace("length:{ℕ}", "length:{Self → ℕ}"),
        TRAIT.replace("result-Deck", "result-Other"),
        TRAIT.replace("trait Deck", "trait Elsewhere"),
        TRAIT.replace("≡ 5", "≤ 5"),
        TRAIT.replace("trait Deck", "trait Deck{} trait Deck"),
    ] {
        stays_open(&code, "result");
    }
}

#[test]
fn a_guard_or_custom_spec_must_not_receive_a_global_suggestion() {
    for post in [
        "ensures {result.right.code ≡ 1 → result.right ≡ v}",
        "ensures {result.right ≡ v} spec { λ run. limited_to (λ _ _. no_effects) this-clauses run }",
    ] {
        stays_open(&DIRECT.replace("ensures {result.right ≡ v}",post),"result.left.code");
    }
}

#[test]
fn open_questions_do_not_get_automatic_contracts() {
    for (src, signal) in [
        ("fn read()->u8 ensures io {length io.new ≡ 1} {}", IoOnly),
        (
            "fn shrink(v:&mut dyn Item)->u8 ensures {result ≤ 1} {}",
            DynamicState,
        ),
        (
            "fn checked(x:u8)->u8 ensures {0 < x} {}",
            InsufficientEvidence,
        ),
    ] {
        let f = function(src);
        let gaps = f.triage();
        assert_eq!(gaps.len(), 1);
        let a = gaps[0].assessment.unwrap();
        assert_eq!((a.status, a.signal, a.source_line), (Open, signal, None));
        assert!(gaps[0].suggestion.is_none());
    }
}

#[test]
fn mixed_derives_are_allowed_but_a_similar_name_is_not_clone() {
    let f = function(&CLONE.replace("derive(Clone)", "derive(Drop, Clone)"));
    assert_eq!(f.triage()[1].assessment.unwrap().signal, DerivedCopy);
    stays_open(
        &CLONE.replace("derive(Clone)", "derive(DeepClone)"),
        "result.version",
    );
}

#[test]
fn an_additional_trait_could_constrain_the_returned_instance() {
    stays_open(&TRAIT.replace("impl Deck", "impl Deck + Score"), "result");
}
