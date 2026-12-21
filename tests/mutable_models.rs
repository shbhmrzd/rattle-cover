use rattle_cover::{
    analyze, analyze_bazel_files, analyze_files, AbstractKind, Evidence::*, Function,
};
use std::collections::BTreeMap;

fn one(source: &str) -> Function {
    let mut review = analyze(source).unwrap();
    assert!(review.skipped.is_empty(), "{:?}", review.skipped);
    assert_eq!(review.functions.len(), 1);
    review.functions.pop().unwrap()
}

#[test]
fn maps_and_sets_keep_their_logical_values_and_siblings() {
    let f = one("use std::collections::{HashMap as Index,BTreeSet};
        struct Cache { slots:Index<u32,Entry>, ids:BTreeSet<u32>, hits:u32 }
        impl Cache { fn update(&mut self)
            ensures {self.new.slots ≡ self.old.slots}
            ensures {self.new.ids.items ≡ []} {} }");
    let b = &f.branches[0].fields;
    assert_eq!(b.len(), 3);
    assert_eq!(f.abstract_outputs["self.new.slots"], AbstractKind::Library);
    assert_eq!(b["self.new.slots"], Preserved);
    assert_eq!(b["self.new.ids"], Unknown);
    assert_eq!(b["self.new.hits"], Unmentioned);
}

#[test]
fn library_paths_need_correct_arity_and_scope() {
    for source in [
        "fn f(x:&mut HashMap<u8,u8>) {}",
        "fn f(x:&mut std::collections::HashMap<u8>) {}",
        "fn f(x:&mut foreign::collections::HashSet<u8>) {}",
        "use other as std; fn f(x:&mut std::sync::Arc<u8>) {}",
        "use std::cell::Cell; use other::Cell; fn f(x:&mut Cell<u8>)->u8 {}",
        "struct M{a:std::collections::HashSet<u8>,b:Missing} fn f(x:&mut M){}",
    ] {
        let r = analyze(source).unwrap();
        assert_eq!(r.skipped.len(), 1, "{source}");
        assert!(r.functions.is_empty());
    }
    let f = one("mod std {pub mod sync {pub struct Arc<T>{item:T}}}
        fn replace(x:&mut std::sync::Arc<u8>) {}");
    assert_eq!(f.branches[0].fields["x.new.item"], Unmentioned);
}

#[test]
fn unit_library_models_do_not_invent_cell_or_atomic_fields() {
    let f = one(
        "use std::cell::{Cell,OnceCell}; use core::sync::atomic::AtomicBool;
        struct Slot{flag:AtomicBool,x:Cell<u8>,y:OnceCell<u32>,id:u8}
        fn reset(s:&mut Slot) ensures {s.new.id ≡ 0} {}",
    );
    assert_eq!(f.branches[0].fields.len(), 1);
    assert_eq!(f.branches[0].fields["s.new.id"], Equality);
    let r = analyze("fn put(c:&mut core::cell::Cell<u8>) {}").unwrap();
    assert!(r.skipped[0].ends_with("no supported result or mutable parameter"));
}

#[test]
fn nested_loans_keep_lend_and_write_back_separate() {
    let f = one("struct Buffer<'a,T> { loan:&'a mut T, done:bool }
        struct Item(pub(crate) u8, pub (u8,u8));
        fn advance(b:&mut Buffer<Item>)
          ensures { b.new.loan.old.field-0 ≡ b.old.loan.old.field-0 }
          ensures { b.new.loan.new.field-1.1 ≡ 3 } {}");
    let b = &f.branches[0].fields;
    assert_eq!(b.len(), 7);
    assert_eq!(b["b.new.loan.old.field-0"], Preserved);
    assert_eq!(b["b.new.loan.new.field-0"], Unmentioned);
    assert_eq!(b["b.new.loan.new.field-1.1"], Equality);
    assert_eq!(b["b.new.loan.old.field-1.1"], Unmentioned);
    assert_eq!(b["b.new.done"], Unmentioned);
}

#[test]
fn lifetime_and_level_elision_respect_models_and_required_binders() {
    let f = one("struct Table<'a,level l> logic l {internal:&'a Missing}
        impl<'a> Model for Table<'a> { ghost Value = { ℕ }; ghost Table = { λ x. 1 }; }
        fn step(t:&mut Table) ensures {t.new ≡ t.old} {}");
    assert_eq!(f.abstract_outputs["t.new"], AbstractKind::Model);
    assert_eq!(f.branches[0].fields["t.new"], Preserved);
    for ty in ["Cache", "Cache<'_>", "Cache<u8>", "Cache<'_,u8,2,u32>"] {
        let r = analyze(&format!(
            "struct Cache<'a,T,const N:usize>{{x:&'a T}}
            fn clear(c:&mut {ty}){{}}"
        ))
        .unwrap();
        assert_eq!(r.skipped.len(), 1, "{ty}");
    }
}

#[test]
fn nested_dyn_and_declared_foreign_types_stay_opaque() {
    let f = one(
        r#"unsafe extern "Rust" {pub type Project; fn import(p:&mut Project);}
        struct State{handle:Project,id:u8}
        fn run(s:&mut State, log:&mut (dyn Sink + Send))
        ensures {s.new.handle.raw ≡ 2} ensures {s.new.id ≡ s.old.id} {}"#,
    );
    assert_eq!(f.abstract_outputs["s.new.handle"], AbstractKind::Foreign);
    assert_eq!(f.abstract_outputs["log.new"], AbstractKind::DynTrait);
    assert_eq!(f.branches[0].fields["s.new.handle"], Unknown);
    assert_eq!(f.branches[0].fields["s.new.id"], Preserved);
    assert_eq!(f.branches[0].fields["log.new"], Unmentioned);
}

#[test]
fn module_and_enum_globs_require_one_unambiguous_source() {
    let f = one("mod values {pub struct Row{id:u8}} enum Op {Add,Sub}
        use values::*; use Op::*; fn update(s:&mut Row, log:&mut Vec<u8>) {}");
    assert_eq!(f.branches[0].fields["s.new.id"], Unmentioned);
    assert!(f.whole_values.contains("log.new"));
    for imports in [
        "mod b{pub struct Row{bad:u8}} use b::*;",
        "use missing::*;",
        "mod b{pub use unrelated::*;} use b::*;",
        "enum Op{Row,Other} use Op::*;",
    ] {
        let r = analyze(&format!(
            "mod a{{pub struct Row{{id:u8}}}} use a::*;
            {imports} fn update(s:&mut Row){{}}"
        ))
        .unwrap();
        assert_eq!(r.skipped.len(), 1, "{imports}");
    }
}

#[test]
fn a_function_import_cannot_hide_its_own_module() {
    let f = one("mod edit{pub struct Row{id:u8} pub fn edit(){}}
        use edit::{edit,Row}; fn clear(s:&mut Row) {}");
    assert_eq!(f.branches[0].fields["s.new.id"], Unmentioned);
}

#[test]
fn only_recognized_harness_loads_and_consistent_binary_edges_supply_types() {
    let mut files = BTreeMap::from([
        (
            "dep/BUILD.bazel".into(),
            "rattle_library(name='dep')".into(),
        ),
        ("dep/src/lib.rt".into(), "pub struct Row{id:u8}".into()),
        (
            "app/src/main.rt".into(),
            "use dep::*; fn write(s:&mut Row) {}".into(),
        ),
    ]);
    let build = "printing_test(name='run',deps=['//dep'])";
    let a = "rattle_binary(name='run',deps=['//dep'])";
    for (rule, expected) in [
        (
            format!("load('//compiler/test-harness:defs.bzl','printing_test') {build}"),
            1,
        ),
        (
            format!("load('//other:defs.bzl','printing_test') {build}"),
            0,
        ),
        (
            format!("load('//compiler/test-harness:defs.bzl',printing_test='other') {build}"),
            0,
        ),
        (
            format!("{a} rattle_binary(name='run.proved',deps=['//dep'])"),
            1,
        ),
        (format!("{a} rattle_binary(name='run.proved',deps=[])"), 0),
        (format!("{a} rattle_binary(name='other',deps=['//dep'])"), 0),
    ] {
        files.insert("app/BUILD.bazel".into(), rule.clone());
        let r = analyze_bazel_files(&files).unwrap();
        assert_eq!(r["app/src/main.rt"].functions.len(), expected, "{rule}");
        assert!(analyze_files(&files).unwrap()["app/src/main.rt"]
            .functions
            .is_empty());
    }
}

#[test]
fn one_unambiguous_module_context_is_required_for_vendored_sources() {
    let sources = BTreeMap::from([
        ("a/lib.rt".into(), "mod util; struct Row{a:u8}".into()),
        ("b/lib.rt".into(), "mod util; struct Row{b:u8}".into()),
        (
            "vendor/util.rt".into(),
            "fn inc(x:&mut crate::Row) {}".into(),
        ),
    ]);
    let aliases = BTreeMap::from([
        ("a/util.rt".into(), "vendor/util.rt".into()),
        ("b/util.rt".into(), "vendor/util.rt".into()),
    ]);
    let result = rattle_cover::analyze_bazel_with_aliases(&sources, &aliases).unwrap();
    assert_eq!(result.len(), 3);
    assert_eq!(result["vendor/util.rt"].skipped.len(), 1);
}

#[test]
fn incomplete_or_specialized_models_do_not_expose_fields_after_elision() {
    let r = analyze(
        "struct Table<'a,T> {raw:&'a T}
        impl<'a> Model for Table<'a,u8> {
            ghost Value = { ℕ }; ghost Table = { λ x. 0 }; }
        fn step(t:&mut Table<u16>) {}",
    )
    .unwrap();
    assert_eq!(r.skipped.len(), 1);
}

#[test]
fn resolving_a_pointer_never_bypasses_a_raw_contract() {
    let f = one("use core::ptr::NonNull;
        fn set(p:&mut NonNull<u8>) ensures {p.new ≡ p.old} {}");
    assert_eq!(f.abstract_outputs["p.new"], AbstractKind::Library);
    assert_eq!(f.branches[0].fields["p.new"], Preserved);
    let r = analyze("fn set(p:&mut std::ptr::NonNull<u8>) requires* {specs.raw p} {}").unwrap();
    assert!(r.skipped[0].ends_with("raw memory contract"));
}
