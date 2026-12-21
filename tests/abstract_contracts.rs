use rattle_cover::{
    analyze, analyze_files,
    diff::{Diff, Level},
    AbstractKind::*,
    Evidence::*,
    Function,
};
use std::collections::BTreeMap;

fn one(source: &str) -> Function {
    let mut r = analyze(source).unwrap();
    assert!(r.skipped.is_empty(), "{:?}", r.skipped);
    assert_eq!(r.functions.len(), 1);
    r.functions.pop().unwrap()
}

const MODEL: &str = "struct Total{low:u8,high:u8}
    impl Model for Total{ghost Value = { ℕ }; ghost Total = { λ low high. low + high };}";

#[test]
fn model_substitutes_for_storage_and_preserves_abstract_state() {
    let f = one(&format!(
        "{MODEL}
        impl Total {{ fn snapshot(&mut self)->Self
            ensures {{ result ≡ self.old }} ensures {{ self.new ≡ self.old }} {{}} }}"
    ));
    assert_eq!(f.abstract_outputs["result"], Model);
    assert_eq!(f.abstract_outputs["self.new"], Model);
    let fields = &f.branches[0].fields;
    assert_eq!(fields.len(), 2);
    assert_eq!(fields["result"], Equality);
    assert_eq!(fields["self.new"], Preserved);
    let json = serde_json::to_string(&f).unwrap();
    assert!(!json.contains("high"));
}

#[test]
fn alias_imported_model_and_generic_const_nested_fields() {
    let r = analyze_files(&BTreeMap::from([
        (
            "lib.rt".into(),
            "mod defs; mod meaning; use defs::Units;
            type Pair = (Units<3>,Units<5>);
            fn pair()->Pair ensures {result.0 ≡ 3} {}"
                .into(),
        ),
        (
            "defs.rt".into(),
            "pub struct Units<const N: usize>{raw:u8}".into(),
        ),
        (
            "meaning.rt".into(),
            "use crate::defs::Units; use core::marker::Model as Logical;
            impl<const N:usize> Logical for Units<N> {
              ghost Value = { ℕ }; ghost Units = { λ raw. raw + N }; }"
                .into(),
        ),
    ]))
    .unwrap();
    let f = &r["lib.rt"].functions[0];
    assert_eq!(f.abstract_outputs.len(), 2);
    assert_eq!(f.branches[0].fields["result.0"], Equality);
    assert_eq!(f.branches[0].fields["result.1"], Unmentioned);
}

#[test]
fn unsupported_projection_stays_inside_its_abstract_path() {
    let f = one(&format!(
        "{MODEL}
        struct Bill{{total:Total,id:u8}}
        fn bill()->Bill ensures {{ result.total.low ≡ 0 }} {{}}"
    ));
    let b = &f.branches[0].fields;
    assert_eq!(b["result.total"], Unknown);
    assert_eq!(b["result.id"], Unmentioned);
}

#[test]
fn owns_needs_a_value_decode_and_definition() {
    let source = "struct Hidden<T>{raw:Foreign<T>}
        unsafe impl<T> Owns for Hidden<T> {
            ghost Value = { T }; ghost decode = { specs.read };
            ghost definition = { specs.owns }; }
        fn update<T>(s:&mut Hidden<T>) ensures {s.new ≡ s.old} {}";
    let f = one(source);
    assert_eq!(f.abstract_outputs["s.new"], Owns);
    assert_eq!(f.branches[0].fields["s.new"], Preserved);
    let incomplete = source.replace("ghost definition = { specs.owns };", "");
    assert_eq!(analyze(&incomplete).unwrap().skipped.len(), 1);
}

#[test]
fn incomplete_ambiguous_or_specialized_models_never_expose_the_storage() {
    let base = "struct Row<T>{raw:T} fn read()->Row<u32>{}";
    let generic = "impl<T> Model for Row<T>{ghost Value = { ℕ }; ghost Row = { λ x. x };}";
    for model in [
        "impl<T> Model for Row<T>{ghost Row = { λ x. x };}".to_string(),
        generic.repeat(2),
        generic.replace("impl<T> Model for Row<T>", "impl Model for Row<u8>"),
    ] {
        assert_eq!(
            analyze(&format!("{base} {model}")).unwrap().skipped.len(),
            1
        );
    }
}

#[test]
fn enum_model_and_braced_levels() {
    let f = one("enum Side { L, R }
        impl core::marker::Model for Side {
          ghost Value = { ℕ }; ghost L = { 1 }; ghost R = { 2 }; }
        struct Out<level l> where l >= { 1 }, logic l { side:Side }
        fn read<level l>()->Out<l> where l >= { 1 }, logic l
          ensures { result.side ≡ 2 } {}");
    assert_eq!(f.abstract_outputs["result.side"], Model);
    assert_eq!(f.branches[0].fields["result.side"], Equality);
}

#[test]
fn callable_bounds_associated_types_and_tuple_results() {
    let r = analyze(
        "fn compose<T>(x:T)->impl Fn(T)->Vec<T> + Clone + Send {}
        fn read<'a>(x:&'a [u8])->impl Iterator<Item=&'a u8> + use<'a>
        ensures { specs.stable result } {}
        fn pair()->(impl Future<Output = (u8, u8)>,impl FnMut()->u8)
        ensures { specs.finished result.0 } {}",
    )
    .unwrap();
    assert_eq!(r.functions.len(), 3, "{:?}", r.skipped);
    assert_eq!(r.functions[0].abstract_outputs["result"], ImplTrait);
    assert_eq!(r.functions[1].branches[0].fields["result"], Mentioned);
    let f = &r.functions[2];
    assert_eq!(f.abstract_outputs.len(), 2);
    assert_eq!(f.branches[0].fields["result.0"], Mentioned);
    assert_eq!(f.branches[0].fields["result.1"], Unmentioned);
}

#[test]
fn method_on_trait_and_returned_value_are_distinct() {
    let f = one("fn get()->impl Suit<Rank=u8> + Drop ensures {result-Suit.size ≡ 13} {}");
    assert_eq!(f.branches[0].fields["result"], Unmentioned);
    assert!(f.trait_members.contains("result-Suit.size"));
    let f = one("fn get()->impl Score ensures {result-Score.value result ≡ 7} {}");
    assert_eq!(f.branches[0].fields["result"], Mentioned);
    assert!(f.trait_members.contains("result-Score.value"));
    let f = one("fn get(x:u8)->u8 ensures { result - x ≡ 1 } {}");
    assert!(f.trait_members.is_empty());
    assert_eq!(f.branches[0].fields["result"], Mentioned);
}

#[test]
fn dyn_argument_retains_its_own_post_state() {
    let f = one("fn count(s:&mut dyn Count)->u8 ensures { result ≡ 7 } {}");
    assert_eq!(f.abstract_outputs["s.new"], DynTrait);
    assert_eq!(f.branches[0].fields["s.new"], Unmentioned);
}

#[test]
fn standard_wrappers_are_qualified_and_external_lookalikes_stay_skipped() {
    let f = one("use std::fmt::{Result as R,Formatter};
        fn render(out:&mut Formatter<'_>)->R{}");
    assert_eq!(f.abstract_outputs["out.new"], Library);
    assert_eq!(f.abstract_outputs["result"], Library);
    let r = analyze(
        "fn a()->Formatter<'_>{} fn b()->foreign::RefDyn<'_,u8>{}
        fn c()->std::other::Result{} fn d()->Missing{}",
    )
    .unwrap();
    assert_eq!(r.skipped.len(), 4);
}

#[test]
fn spec_post_is_the_only_source_of_output_evidence() {
    let f = one("fn clear(s:&mut u8)->u8
        spec { λ run. total_if (λ _ s. s.new ≡ 3) (λ _ _. no_effects)
                 (λ _ s. s.new ≡ 0) run (λ _ _ result. result ≡ 1) } {}");
    assert_eq!(f.specs, ["total_if"]);
    let b = &f.branches[0].fields;
    assert_eq!(b["result"], Equality);
    assert_eq!(b["s.new"], Unmentioned);
}

#[test]
fn separate_triples_do_not_fill_each_others_gaps() {
    let f = one("fn assign(x:&mut u8)->u8
        spec { λ run. partial (λ _ _. any_effects) (λ _ _. ⊤) run
                           (λ _ x _. x.new ≡ x.old)
                     × total (λ _ _. no_effects) (λ _ _. ⊤) run
                           (λ _ _ result. result ≡ 4) } {}");
    assert_eq!(f.branches.len(), 2);
    assert_ne!(f.branches[0].condition, f.branches[1].condition);
    assert_eq!(f.branches[0].fields["x.new"], Preserved);
    assert_eq!(f.branches[0].fields["result"], Unmentioned);
    assert_eq!(f.branches[1].fields["x.new"], Unmentioned);
    assert_eq!(f.branches[1].fields["result"], Equality);
}

#[test]
fn delegation_requires_an_explicit_reference_to_other_clauses() {
    for spec in [
        "limited_to (λ _ _. no_effects) this-clauses run",
        "total (λ _ _. any_effects) requires run ensures",
    ] {
        let f = one(&format!(
            "fn id(x:u8)->u8 ensures {{result ≡ x}} spec {{ λ run. {spec} }} {{}}"
        ));
        assert_eq!(f.branches[0].fields["result"], Equality);
    }
}

#[test]
fn unsupported_specs_do_not_fall_back_to_ordinary_ensures() {
    for bad in [
        "specs.proof run",
        "limited_to (λ _ _. no_effects) other run",
        "partial (λ _ _. any_effects) requires wrong ensures",
        "partial (λ _ _. any_effects) requires run (λ _ x result. ⊤)",
    ] {
        let src = format!("fn f(x:u8)->u8 ensures {{result ≡ 1}} spec {{ λ run. {bad} }} {{}}");
        assert_eq!(analyze(&src).unwrap().skipped.len(), 1, "{bad}");
    }
}

#[test]
fn unsupported_post_binders_are_skipped() {
    for binders in ["_ result", "_ other result", "_ x _"] {
        let s = format!(
            "fn f(x:u8)->u8 spec {{λ run. total (λ _ _. any_effects) requires run
                                    (λ {binders}. result ≡ 1)}} {{}}"
        );
        assert_eq!(analyze(&s).unwrap().skipped.len(), 1);
    }
}

#[test]
fn reflexive_quantified_post_recovers_whole_record_equality() {
    let f = one("struct Point{x:u8} impl Point{ fn copy(self)->Self
        spec { λ run. partial (λ _ _. any_effects) (λ _ _. ⊤) run
               (λ _ self result. (other : Self) → other ≡ self → other ≡ result) } {} }");
    assert_eq!(f.branches[0].fields["result.x"], Equality);
}

#[test]
fn io_post_is_separate_from_per_call_invariants_and_raw_memory() {
    let f = one(
        "fn f()->u8 requires io {io.old ≡ []} always io {length io.log ≤ 1}
                ensures io {result ≡ 1} {}",
    );
    assert_eq!(f.abstract_outputs["io.new"], IoLog);
    assert_eq!(f.branches[0].fields["result"], Equality);
    assert_eq!(f.branches[0].fields["io.new"], Unmentioned);
    let g = one("fn g() ensures io {io.new ≡ io.old} {}");
    assert_eq!(g.branches[0].fields["io.new"], Preserved);
    assert_eq!(
        analyze("fn raw()->u8 ensures* {result ≡ 1} {}")
            .unwrap()
            .skipped
            .len(),
        1
    );
}

#[test]
fn lost_logical_equality_is_a_regression_and_changed_model_needs_review() {
    let a = format!("{MODEL} fn read()->Total ensures {{result ≡ 0}} {{}}");
    for (b, level) in [
        (a.replace("low + high", "low"), Level::Review),
        (a.replace("ensures {result ≡ 0}", ""), Level::Regression),
    ] {
        let mut d = Diff::default();
        d.compare("f.rt", &analyze(&a).unwrap(), &analyze(&b).unwrap())
            .unwrap();
        assert_eq!(d.findings.len(), 1);
        assert_eq!(d.findings[0].level, level);
    }
}

#[test]
fn precise_captures_do_not_hide_later_declarations() {
    let s = "fn opaque<T>(v:T)->impl Clone + use<T>{}
             use std::marker as m;
             struct Item(u8);
             impl m::Model for Item {ghost Value = { ℕ };ghost Item = { λ it. it };}
             fn item()->Item{}";
    let r = analyze(s).unwrap();
    assert_eq!(r.functions.len(), 2);
    assert_eq!(r.functions[1].abstract_outputs["result"], Model);
}

#[test]
fn every_modeled_variant_needs_a_mapping() {
    let s = "enum Mode{Off,On(u8)} impl Model for Mode {
              ghost Value = { ℕ }; ghost Off = { 0 }; } fn get()->Mode{}";
    assert_eq!(analyze(s).unwrap().skipped.len(), 1);
}

#[test]
fn skipped_imports_name_the_unresolved_dependency() {
    let r = analyze("use other::Ticket as Pass; fn get()->Pass {}").unwrap();
    assert!(r.skipped[0].ends_with("unresolved imported result type other::Ticket"));
}
