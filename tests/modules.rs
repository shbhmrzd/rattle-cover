use rattle_cover::{analyze, analyze_files, Evidence::*, Review};
use std::collections::BTreeMap;

fn project(files: &[(&str, &str)]) -> BTreeMap<String, Review> {
    analyze_files(
        &files
            .iter()
            .map(|(p, s)| (p.to_string(), s.to_string()))
            .collect(),
    )
    .unwrap()
}

#[test]
fn instantiate_imports_in_the_callers_module() {
    let r = project(&[
        ("src/lib.rt", "pub mod types; mod api;"),
        (
            "src/types.rt",
            "pub struct Payload{wrong:u32}
            pub struct Frame<T>{pub data:T, seq:u64}
            pub type Event<T> = Frame<T>;",
        ),
        (
            "src/api.rt",
            "use crate::types::{Event as E,Frame};
            struct Payload{id:u8, owner:u64}
            fn read()->E<Frame<Payload>> ensures { result.data.data.id ≡ 1 } {}",
        ),
    ]);
    let f = &r["src/api.rt"].functions[0];
    let b = &f.branches[0].fields;
    assert_eq!(b.len(), 4);
    assert_eq!(b["result.data.data.id"], Equality);
    assert_eq!(b["result.data.data.owner"], Unmentioned);
    assert!(f.whole_values.is_empty());
}

#[test]
fn reexports_and_qualified_paths_across_nested_modules() {
    let r = project(&[
        (
            "lib.rt",
            "mod storage; pub use storage::Row as Root; mod api;",
        ),
        (
            "storage/mod.rt",
            "pub mod record; pub use self::record::Row;",
        ),
        ("storage/record.rt", "pub struct Row { owner:u64 }"),
        (
            "api.rt",
            "use super::Root; fn read(x:&mut Root)->crate::storage::record::Row
            ensures { x.new ≡ x.old } ensures { result.owner ≡ x.old.owner } {}",
        ),
    ]);
    let fields = &r["api.rt"].functions[0].branches[0].fields;
    assert_eq!(fields["result.owner"], Equality);
    assert_eq!(fields["x.new.owner"], Preserved);
}

#[test]
fn no_cross_crate_or_unlinked_sibling_fallback() {
    let r = project(&[
        ("a/src/lib.rt", "mod data; use data::Item; fn a()->Item{}"),
        ("a/src/data.rt", "pub struct Item{x:u8}"),
        ("b/src/lib.rt", "use data::Item; fn b()->Item{}"),
        ("b/src/data.rt", "pub struct Item{y:bool}"),
        ("c/src/lib.rt", "mod data; fn c()->data::Item{}"),
        ("c/src/data.rt", "pub struct Item{z:u8}"),
    ]);
    assert!(r["a/src/lib.rt"].functions[0].branches[0]
        .fields
        .contains_key("result.x"));
    assert_eq!(r["b/src/lib.rt"].skipped.len(), 1);
    assert!(r["c/src/lib.rt"].functions[0].branches[0]
        .fields
        .contains_key("result.z"));
}

#[test]
fn ambiguous_imports_recursive_aliases_and_custom_models_are_skipped() {
    let r = project(&[
        (
            "lib.rt",
            "mod model; mod other; use model::Id; use other::Id;
            type Loop<T> = Loop<T>;
            fn ambiguous()->Id{} fn recursive()->Loop<u8>{}
            fn custom()->model::Opaque<u8>{}",
        ),
        (
            "model.rt",
            "pub struct Id{x:u8} pub struct Opaque<T>{inner:T}",
        ),
        (
            "other.rt",
            "pub struct Id{y:u8} use crate::model::Opaque;
            impl<T> Model for Opaque<T>{ghost Value = { T };}",
        ),
    ]);
    assert_eq!(r["lib.rt"].skipped.len(), 3);
    assert!(r["lib.rt"].functions.is_empty());
}

#[test]
fn generic_receiver_and_specialization() {
    let r = analyze(
        "struct Slot<T>{ item:T, full:bool }
        impl<T: Drop> Slot<T> {fn update(&mut self, x:T)
            ensures {self.new.item ≡ x} ensures {self.new.full ≡ self.old.full} {}}
        struct Key{ value:u64 }
        impl Slot<Key> { fn build()->Self ensures {result.item.value ≡ 42} {} }",
    )
    .unwrap();
    let f = &r.functions[0];
    assert_eq!(f.name, "Slot::update");
    assert!(f.whole_values.contains("self.new.item"));
    assert_eq!(f.branches[0].fields["self.new.full"], Preserved);
    assert_eq!(
        r.functions[1].branches[0].fields["result.item.value"],
        Equality
    );
    assert!(r.functions[1].whole_values.is_empty());
}

#[test]
fn generic_alias_where_and_ghost_clauses() {
    let r = analyze(
        "struct Buffer<T,const N:usize>{current:T, valid:bool, data:[T;N]}
        type Cache<U> = Buffer<U,4>;
        fn peek<'a, T: Drop>(c:&'a mut Cache<T>) -> T where T: Copy
        ghost limit: { ℕ } total_if { ⊤ } ensures {result ≡ c.old.current}
        ensures { c.new.valid ≡ false } canceled { c.new ≡ c.old } {}",
    )
    .unwrap();
    let f = &r.functions[0];
    let fields = &f.branches[0].fields;
    assert_eq!(fields["result"], Equality);
    assert_eq!(fields["c.new.current"], Unmentioned);
    assert_eq!(fields["c.new.valid"], Equality);
    assert_eq!(fields["c.new.data"], Unmentioned);
    assert_eq!(f.whole_values.len(), 3);
}

#[test]
fn distinguish_generic_abstract_values_and_concrete_fields() {
    let r = analyze(
        "struct Pair<T,U>(T,U);
        fn make<T>(x:T)->Pair<T, u8>
        ensures { result.field-0 ≡ x } ensures { result.field-1 ≡ 0 } {}
        fn scalar()->&'static u8 ensures { result.now ≡ 1 } {}
        fn vector<T>(s:&mut Vec<T>) ensures {s.new ≡ s.old} {}",
    )
    .unwrap();
    let f = &r.functions[0];
    assert_eq!(f.branches[0].fields["result.field-0"], Equality);
    assert_eq!(f.branches[0].fields["result.field-1"], Equality);
    assert!(f.whole_values.contains("result.field-0"));
    assert_eq!(r.functions[1].branches[0].fields["result.now"], Equality);
    assert_eq!(r.functions[2].branches[0].fields["s.new"], Preserved);
}

#[test]
fn no_guessing_when_binders_or_modules_are_missing() {
    let r = analyze(
        "struct Cell<T>{item:T} fn a()->Cell{} fn b()->Cell<u8,u8>{}
        fn c()->Cell<Missing>{} fn d()->foreign::Vec<u8>{}
        type Test = fn(u8)->u8; const F: fn() -> u8 = || 1;",
    )
    .unwrap();
    assert_eq!(r.skipped.len(), 4);
    assert!(r.functions.is_empty());
}

#[test]
fn whole_record_equality_and_opaque_predicates_stay_distinct() {
    let r = analyze(
        "struct Row{a:u32,b:u8}
        fn copy(x:Row)->Row ensures { result ≡ x } {}
        fn check()->Row ensures {specs.Ok result} {}",
    )
    .unwrap();
    assert!(r.functions[0].branches[0]
        .fields
        .values()
        .all(|e| *e == Equality));
    assert!(r.functions[1].branches[0]
        .fields
        .values()
        .all(|e| *e == Unknown));
}

#[test]
fn generic_borrow_tracks_lending_separately_from_writeback() {
    let r = analyze(
        "fn lend<'a,T>(s:&'a mut [T])->&'a mut T
        ensures { result.old ≡ specs.head s.old }
        ensures { s.new ≡ specs.replace s.old result.new } {}",
    )
    .unwrap();
    let b = &r.functions[0].branches[0].fields;
    assert_eq!(b["result.old"], Equality);
    assert_eq!(b["result.new"], Mentioned);
    assert_eq!(b["s.new"], Mentioned);
    let r = analyze(
        "fn bad<'a,T>(s:&'a mut T)->&'a mut T
        ensures { result.old ≡ s.old } {}",
    )
    .unwrap();
    let b = &r.functions[0].branches[0].fields;
    assert_eq!(b["result.new"], Unmentioned);
    assert_eq!(b["s.new"], Unmentioned);
}

#[test]
fn cycle_and_ambiguous_module_paths_are_bounded() {
    let r = project(&[
        (
            "lib.rt",
            "mod lib; mod data; use self::X as Y; use self::Y as X;
         fn a()->data::Row{} fn b()->X{} fn c()->crate::Missing{}",
        ),
        ("data/mod.rt", "pub struct Row{x:u8}"),
        ("data.rt", "pub struct Row{y:u32}"),
    ]);
    assert_eq!(r["lib.rt"].skipped.len(), 3);
}

#[test]
fn imported_receiver_and_nested_self_use_the_impl_module() {
    let r = project(&[
        ("lib.rt", "mod api; mod types;"),
        (
            "types.rt",
            "pub struct Slot<T>{item:T} pub struct Wrapper<T>{value:T}",
        ),
        (
            "api.rt",
            "use crate::types::{Slot as Store, Wrapper};
        struct Key{owner:u8}
        impl Store<Key> {
            pub fn copy(&mut self) -> Wrapper<Self>
                ensures { result.value.item.owner ≡ self.old.item.owner }
                ensures { self.new ≡ self.old } {}
        }
        impl<T> crate::types::Slot<T> {
            pub fn borrow(&self) -> &Self {}
        }",
        ),
    ]);
    let fs = &r["api.rt"].functions;
    assert_eq!(fs.len(), 2);
    assert_eq!(fs[0].name, "Store::copy");
    let fields = &fs[0].branches[0].fields;
    assert_eq!(fields["result.value.item.owner"], Equality);
    assert_eq!(fields["self.new.item.owner"], Preserved);
    assert_eq!(fs[1].name, "crate::types::Slot::borrow");
    assert!(fs[1].whole_values.contains("result.now.item"));
}

#[test]
fn unresolved_or_ambiguous_impl_targets_do_not_bind_to_other_crates() {
    let r = project(&[
        (
            "lib.rt",
            "mod a; mod b; use a::Id; use b::Id;
            impl Id { fn bad()->u8 {} }
            impl external::Id { fn other()->u8 {} }",
        ),
        ("a.rt", "pub struct Id{x:u8}"),
        ("b.rt", "pub struct Id{y:u8}"),
    ]);
    assert!(r["lib.rt"].functions.is_empty());
}
