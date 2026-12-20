use rattle_cover::{
    analyze,
    diff::{Diff, Level},
    Evidence::*,
};

fn diff(a: &str, b: &str) -> Diff {
    let mut d = Diff::default();
    d.compare("lib.rt", &analyze(a).unwrap(), &analyze(b).unwrap())
        .unwrap();
    d
}

const GOOD: &str = include_str!("../examples/state_fixed.rt");
const WEAK: &str = include_str!("../examples/state.rt");

#[test]
fn points_to_the_exact_regression() {
    let d = diff(GOOD, WEAK);
    assert_eq!(d.findings.len(), 1);
    let f = &d.findings[0];
    assert_eq!(f.function, "Booking::reserve");
    assert_eq!(f.condition.as_deref(), Some("result ≡ false"));
    assert_eq!(f.field.as_deref(), Some("self.new.owner"));
    assert_eq!(f.new_line, Some(11));
    assert_eq!((f.before, f.after), (Some(Preserved), Some(Unmentioned)));
    assert_eq!(d.summary.regressions, 1);
    assert_eq!(diff(WEAK, GOOD).summary.improvements, 1);
}

#[test]
fn unchanged_debt_and_body_edits_are_quiet() {
    let edited = format!(
        "// heading\n{}",
        WEAK.replace("self.owner = id;", "self.owner = 0;")
    );
    assert!(diff(WEAK, &edited).findings.is_empty());
    let a = "fn f()->u8 ensures { result ≡ 1 } requires { ⊤ } {}";
    let b = "fn f() -> u8 requires { ⊤ } ensures { /* note */ result ≡ 1 } {}";
    assert!(diff(a, b).findings.is_empty());
}

#[test]
fn loss_of_preservation_even_though_field_still_mentioned() {
    let altered = WEAK.replace("self.new.slot ≡ self.old.slot }", "self.new.slot ≡ 0 }");
    let d = diff(WEAK, &altered);
    assert_eq!(d.summary.regressions, 1);
    assert_eq!(d.findings[0].before, Some(Preserved));
    assert_eq!(d.findings[0].after, Some(Equality));
}

#[test]
fn changed_value_same_label_and_dropped_clause() {
    let a = "fn f()->u8 ensures {result ≡ 1} {}";
    assert_eq!(diff(a, &a.replace('1', "2")).summary.review, 1);
    assert_eq!(diff(a, &a.replace('≡', "≤")).summary.regressions, 1);
    assert_eq!(diff(a, "fn f()->u8{}").summary.regressions, 1);
    let b = "fn f()->bool ensures {result ≡ true} {}";
    assert_eq!(diff(b, &b.replace("true", "false")).summary.review, 1);
}

#[test]
fn removing_a_whole_branch_is_visible() {
    let after = GOOD
        .lines()
        .filter(|s| !s.contains("ensures rejected"))
        .collect::<Vec<_>>()
        .join("\n");
    let d = diff(GOOD, &after);
    assert_eq!(d.summary.review, 1);
    assert_eq!(d.findings[0].condition.as_deref(), Some("result ≡ false"));
}

#[test]
fn structural_changes_are_reported() {
    let old = "struct S{x:u8} fn f()->S ensures {result.x ≡ 0} {}";
    let extended = old.replace("x:u8", "x:u8,y:bool");
    assert_eq!(diff(old, &extended).summary.regressions, 1);
    assert_eq!(diff(&extended, old).summary.review, 1);
    assert_eq!(diff(old, "").summary.review, 1);
    assert_eq!(diff(old, "fn f()->External{}").summary.review, 1);
    assert_eq!(diff("", old).summary.regressions, 0);
    assert_eq!(diff("", WEAK).summary.regressions, 1);
}

#[test]
fn opaque_conditions_never_count_as_proved_or_definite_loss() {
    let a = "fn f(x:&mut u8) ensures {x.new ≡ 2} {}";
    let b = "fn f(x:&mut u8) ensures {specs.Unknown x} {}";
    for d in [diff(a, b), diff(b, a)] {
        assert_eq!(d.findings.len(), 1);
        assert_eq!(d.findings[0].level, Level::Review);
    }
}

#[test]
fn duplicate_names_are_not_silently_overwritten() {
    let r = analyze("fn f()->u8{} fn f()->u8{}").unwrap();
    assert!(Diff::default().compare("x.rt", &r, &r).is_err());
}

#[test]
fn concrete_outputs_survive_generic_input_binders() {
    let r = analyze(
        "fn count<'a, T: Map<K, V>, F: Fn(T) -> u8>(v:&'a T, f:F)->u8 ensures { result ≡ 0 } {}
        fn clear<T:Clone>(value:&T, n:&mut u32) ensures { n.new ≡ 0 } {}
        fn abstract_value<T>() -> T {}
        struct S {value:u8} fn shadow<S>()->S {}",
    )
    .unwrap();
    assert_eq!(r.functions.len(), 4);
    assert!(r.skipped.is_empty());
    for f in &r.functions[2..] {
        assert!(f.whole_values.contains("result"));
        assert!(!f.branches[0].fields.contains_key("result.value"));
    }
    assert_eq!(r.functions[0].branches[0].fields["result"], Equality);
    assert_eq!(r.functions[1].branches[0].fields["n.new"], Equality);
}
