use rattle_cover::{analyze, Evidence::*, Function};

fn function(src: &str) -> Function {
    let mut r = analyze(src).unwrap();
    assert_eq!(r.functions.len(), 1);
    r.functions.remove(0)
}

#[test]
fn gap_in_rejection_only() {
    let f = function(include_str!("../examples/booking.rt"));
    assert_eq!(f.line, 4);
    assert_eq!(f.branches.len(), 2);
    let rejected = &f.branches[0];
    assert_eq!(rejected.line, 7);
    assert_eq!(rejected.condition, "result.2 ≡ 0");
    assert_eq!(rejected.fields["result.2"], Selector);
    assert_eq!(rejected.fields["result.1"], Unmentioned);
    assert_eq!(f.branches[1].fields["result.1"], Equality);
}

#[test]
fn restored_owner() {
    let f = function(include_str!("../examples/booking_fixed.rt"));
    assert!(f.branches.iter().all(|b| b.fields["result.1"] == Equality));
}

#[test]
fn unrelated_guard_does_not_mask_missing_field() {
    let f = function(
        "fn put(x:u8)->(u8,u8,u8)
        ensures { x ≤ 4 → result.2 ≡ 0 }
        ensures { result.2 ≡ 1 → x < 8 → result.1 ≡ 4 }
        ensures { result.2 ≡ 0 → result.0 ≡ x } {}",
    );
    assert_eq!(f.branches[0].fields["result.1"], Unmentioned);
    assert_eq!(f.branches[1].fields["result.1"], Unknown);
}

#[test]
fn combines_named_and_unconditional_clauses() {
    let f = function(
        "fn split(x: u8) -> (u8, u8, u8, bool,)
        requires { x < 255 }
        ensures first { result.3 ≡ true → result.0 ≡ x }
        ensures { (result.3 ≡ true) → result.1 ≤ x }
        ensures always_two { 2 ≡ result.2 } {}",
    );
    assert_eq!(f.branches.len(), 1);
    let fields = &f.branches[0].fields;
    assert_eq!(fields["result.0"], Equality);
    assert_eq!(fields["result.1"], Mentioned);
    assert_eq!(fields["result.2"], Equality);
}

#[test]
fn whole_tuple_spec_is_opaque() {
    let f = function("fn pair()->(u8,u8) ensures { specs.Valid result } {}");
    assert!(f.branches[0].fields.values().all(|v| *v == Unknown));
}

#[test]
fn handles_nested_comments_and_literals() {
    let f = function(
        r##"
        /* fn fake()->u8{} /* fake */ */
        // fn ignored()->u8{}
        fn actual()->(u8,u8)
            ensures {
                {- result.1 ≡ 1 {- no -} -}
                result.0 ≡ 3 -- result.1 ≡ 4
            } {
                let a = "fn fake() -> u8 {";
                let b = r#" " } fn fake() -> u8 {} "#;
                let c = '}';
            }"##,
    );
    assert_eq!(f.name, "actual");
    assert_eq!(f.line, 4);
    assert_eq!(f.branches[0].fields["result.1"], Unmentioned);
}

#[test]
fn guards_with_different_selectors_are_not_alternatives() {
    let f = function(
        "fn f()->(u8,u8,u8)
        ensures { result.1 ≡ 1 → result.0 ≡ 0 }
        ensures { result.2 ≡ 0 → result.1 ≡ 1 } {}",
    );
    assert_eq!(f.branches[0].fields["result.2"], Unknown);
}

#[test]
fn no_postcondition_is_visible() {
    let f = function("fn f(x:u8)->u8 requires { x < 3 } {x}");
    assert_eq!(f.branches[0].fields["result"], Unmentioned);
}

#[test]
fn malformed_input_is_an_error() {
    for s in [
        "fn f() -> u8 {",
        "/*",
        "fn f()->u8 ensures x ;",
        "fn f() { \"bad",
        "fn f(]",
    ] {
        assert!(analyze(s).is_err(), "{s}");
    }
}

#[test]
fn handles_option_and_nested_tuples_and_ignores_unresolved_impls() {
    let r =
        analyze("fn g()->Option<u8>{} fn h()->(u8,(u8,u8)){} impl A {fn x()->u8{}} fn a()->u8{}")
            .unwrap();
    assert!(r.skipped.is_empty());
    assert_eq!(r.functions.len(), 3);
    assert!(r.functions[0].whole_values.contains("result"));
    assert_eq!(r.functions[1].branches[0].fields["result.1.0"], Unmentioned);
    assert_eq!(r.functions[2].name, "a");
}
