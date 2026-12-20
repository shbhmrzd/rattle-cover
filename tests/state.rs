use rattle_cover::{analyze, Evidence::*, Function};

fn one(src: &str) -> Function {
    let mut r = analyze(src).unwrap();
    assert!(r.skipped.is_empty(), "{:?}", r.skipped);
    assert_eq!(r.functions.len(), 1);
    r.functions.remove(0)
}

#[test]
fn named_nested_result_and_forward_declaration() {
    let f = one("fn copy(input:&Outer)->Outer
        ensures { result.item.id ≡ input.now.item.id } {}
        struct Outer { pub item: Inner, pub(crate) size: u32 }
        struct Inner { id:u8, hits:u8, ghost valid:{ hits ≤ 255 }, }");
    let b = &f.branches[0].fields;
    assert_eq!(b.len(), 3);
    assert_eq!(b["result.item.id"], Equality);
    assert_eq!(b["result.item.hits"], Unmentioned);
    assert_eq!(b["result.size"], Unmentioned);
}

#[test]
fn explicit_result_and_mutation_are_independent() {
    let f = one("struct Outcome { ok:bool, id:u64 }
        fn claim(n:&mut u64)->Outcome
        ensures { result.ok ≡ true → (result.id ≡ n.old) × (n.new ≡ 0) }
        ensures { result.ok ≡ false → result.id ≡ n.old } {}");
    assert_eq!(f.branches[0].fields["n.new"], Unmentioned);
    assert_eq!(f.branches[0].fields["result.id"], Equality);
    assert_eq!(f.branches[1].fields["n.new"], Equality);
}

#[test]
fn receiver_preserves_one_field_per_condition() {
    let f = one(include_str!("../examples/state.rt"));
    assert_eq!(f.name, "Booking::reserve");
    assert_eq!(f.line, 9);
    assert_eq!(f.branches[0].condition, "result ≡ false");
    assert_eq!(f.branches[0].fields["self.new.owner"], Unmentioned);
    assert_eq!(f.branches[1].fields["self.new.owner"], Equality);
    for branch in f.branches {
        assert_eq!(branch.fields["self.new.slot"], Preserved);
    }
}

#[test]
fn whole_state_preservation_expands_to_every_field() {
    let f = one(include_str!("../examples/state_fixed.rt"));
    let b = &f.branches[0].fields;
    assert_eq!(b["self.new.owner"], Preserved);
    assert_eq!(b["self.new.slot"], Preserved);
    assert_eq!(b["result"], Selector);
}

#[test]
fn subtree_preservation_is_not_global() {
    let f = one(
        "struct Pair { x:u8, y:u8 } struct State {p:Pair, previous:Pair}
        fn reset(s:&mut State) -> () ensures { s.old.p ≡ s.new.p } {}",
    );
    let b = &f.branches[0].fields;
    assert_eq!(b.len(), 4);
    assert_eq!(b["s.new.p.x"], Preserved);
    assert_eq!(b["s.new.p.y"], Preserved);
    assert_eq!(b["s.new.previous.x"], Unmentioned);
}

#[test]
fn multiple_borrows_never_confuse_old_and_new() {
    let f = one("fn move_value(a:&mut u8,b:&mut u8,c:&u8)
        requires { a.old < c.now }
        ensures { b.new ≡ a.old } {}");
    let b = &f.branches[0].fields;
    assert_eq!(b.len(), 2);
    assert_eq!(b["a.new"], Unmentioned);
    assert_eq!(b["b.new"], Equality);
}

#[test]
fn output_relations_are_not_independent_assignments() {
    let f = one("fn identity(a:&mut u8,b:&mut u8) -> u8
        ensures { a.new ≡ a.new }
        ensures { result ≡ b.new } {}");
    assert!(f.branches[0].fields.values().all(|v| *v == Mentioned));
}

#[test]
fn opaque_predicates_do_not_hide_other_gaps() {
    let f = one("struct Record { item:u8, count:u8 }
        fn update(s:&mut Record, t:&mut Record, u:&mut Record)
        ensures { specs.Ok s.new × specs.Valid t } {}");
    let b = &f.branches[0].fields;
    assert_eq!(b["s.new.item"], Unknown);
    assert_eq!(b["t.new.count"], Unknown);
    assert_eq!(b["u.new.item"], Unmentioned);
}

#[test]
fn state_can_select_the_outcome() {
    let f = one("struct Flag {active:bool, number:u32}
        fn update(s:&mut Flag)
        ensures { s.new.active ≡ true → s.new.number ≡ 1 }
        ensures { s.new.active ≡ false → s.new.number ≡ s.old.number } {}");
    assert_eq!(f.branches[0].fields["s.new.active"], Selector);
    assert_eq!(f.branches[0].fields["s.new.number"], Preserved);
    assert_eq!(f.branches[1].fields["s.new.number"], Equality);
}

#[test]
fn skips_models_cycles_and_unresolved_types() {
    let r = analyze(
        "struct Custom { x:u8 } struct Cycle { next:Cycle }
        fn read()->Custom{} fn reset(c:&mut Cycle){} fn extern_type(x:&mut Foreign)->u8{}
        impl Model for Custom { ghost Value = { Unit }; }",
    )
    .unwrap();
    assert!(r.functions.is_empty());
    assert_eq!(r.skipped.len(), 3);
}

#[test]
fn mutable_tuple_and_self_constructor() {
    let f = one("struct Point {x:u8, y:u8}
        impl Point { fn take(input:&mut (u8,u8))->Self
            ensures { input.new.0 ≡ input.old.0 }
            ensures { result.x ≡ input.old.0 } {} }");
    let b = &f.branches[0].fields;
    assert_eq!(b["input.new.0"], Preserved);
    assert_eq!(b["input.new.1"], Unmentioned);
    assert_eq!(b["result.x"], Equality);
    assert_eq!(b["result.y"], Unmentioned);
}

#[test]
fn explicit_lifetime_and_mutable_unit_function() {
    let f = one("fn clear<'a>(target:&'a mut u8) ensures { target.new ≡ 0 } {}");
    assert_eq!(f.branches[0].fields["target.new"], Equality);
}

#[test]
fn no_contract_reports_all_mutable_fields() {
    let f = one("struct Pair{x:u32,y:u32} fn clear(state:&mut Pair){state.x=0;}");
    assert_eq!(f.branches[0].fields.len(), 2);
    assert!(f.branches[0].fields.values().all(|e| *e == Unmentioned));
}
