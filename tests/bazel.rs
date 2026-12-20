use rattle_cover::{analyze_bazel_files, analyze_files, Evidence::*, Review};
use std::collections::BTreeMap;

type Files = BTreeMap<String, String>;

fn workspace() -> Files {
    BTreeMap::from([
        (
            "dep/BUILD.bazel".into(),
            "rattle_library(name = 'dep')".into(),
        ),
        (
            "dep/src/lib.rt".into(),
            "pub struct Ticket(pub u8); pub enum Shape { Circle, Square }".into(),
        ),
        (
            "app/BUILD.bazel".into(),
            r#"
            # rattle_binary(name="bogus")
            load("//bazel:rules.bzl", "rattle_binary")
            rattle_binary(name = "app", deps = ["//dep", "@other//missing"],)
        "#
            .into(),
        ),
        ("app/src/main.rt".into(), "mod api;".into()),
        (
            "app/src/api.rt".into(),
            "use dep::{Ticket as Pass, Shape};
          fn get()->Pass {}
          fn shape(x:Shape)->Shape ensures { result ≡ x } {}"
                .into(),
        ),
    ])
}

fn api(files: &Files) -> Review {
    analyze_bazel_files(files)
        .unwrap()
        .remove("app/src/api.rt")
        .unwrap()
}

#[test]
fn opt_in_links_declared_types_without_executing_a_build() {
    let files = workspace();
    assert_eq!(
        analyze_files(&files).unwrap()["app/src/api.rt"]
            .skipped
            .len(),
        2
    );
    let result = analyze_bazel_files(&files).unwrap();
    assert_eq!(result.len(), 3);
    let f = &result["app/src/api.rt"].functions;
    assert_eq!(f[0].branches[0].fields["result.field-0"], Unmentioned);
    assert_eq!(f[1].branches[0].fields["result"], Equality);
    assert!(f[1].whole_values.contains("result"));
}

#[test]
fn named_target_reexports_and_generic_arguments_keep_their_scopes() {
    let mut files = workspace();
    files.insert(
        "dep/BUILD.bazel".into(),
        "rattle_library(name='records')".into(),
    );
    files.insert(
        "dep/src/lib.rt".into(),
        "mod types; pub use types::Boxed;".into(),
    );
    files.insert(
        "dep/src/types.rt".into(),
        "pub struct Boxed<T>{pub data:T}".into(),
    );
    files.insert(
        "app/BUILD.bazel".into(),
        "rattle_binary(name='app',deps=['//dep:records'])".into(),
    );
    files.insert(
        "app/src/api.rt".into(),
        "struct Id{id:u8} fn read()->records::Boxed<Id> {}".into(),
    );
    assert_eq!(
        api(&files).functions[0].branches[0].fields["result.data.id"],
        Unmentioned
    );
}

#[test]
fn dynamic_or_unavailable_dependencies_stay_unresolved() {
    let mut files = workspace();
    for deps in [
        "[]",
        "[//dep]",
        "['//dep:other']",
        "select({'//x':['//dep']})",
        "['//dep'] + MORE",
        "['@other//dep']",
        "['//../dep']",
        "['//dep'] #",
    ] {
        files.insert(
            "app/BUILD.bazel".into(),
            format!("rattle_binary(name='app',deps={deps})"),
        );
        assert_eq!(api(&files).skipped.len(), 2, "{deps}");
    }
}

#[test]
fn no_leakage_through_undeclared_packages_or_local_paths() {
    let mut files = workspace();
    files.insert(
        "other/BUILD.bazel".into(),
        "rattle_library(name='other')".into(),
    );
    files.insert("other/src/lib.rt".into(), "fn x()->dep::Ticket{}".into());
    files.insert(
        "app/src/api.rt".into(),
        "fn a()->crate::dep::Ticket{} fn b()->self::dep::Ticket{} fn c()->super::dep::Ticket{}"
            .into(),
    );
    let report = analyze_bazel_files(&files).unwrap();
    assert_eq!(report["other/src/lib.rt"].skipped.len(), 1);
    assert_eq!(report["app/src/api.rt"].skipped.len(), 3);
}

#[test]
fn local_module_wins_and_missing_module_never_falls_through() {
    let mut files = workspace();
    files.insert(
        "app/src/api.rt".into(),
        "mod dep; fn get()->dep::Ticket{}".into(),
    );
    assert_eq!(api(&files).skipped.len(), 1);
    files.insert(
        "app/src/api/dep.rt".into(),
        "pub struct Ticket{local:u8}".into(),
    );
    assert!(api(&files).functions[0].branches[0]
        .fields
        .contains_key("result.local"));
}

#[test]
fn ambiguous_deps_and_multiple_build_variants_are_skipped() {
    let mut files = workspace();
    files.insert(
        "alt/BUILD.bazel".into(),
        "rattle_library(name='dep')".into(),
    );
    files.insert(
        "alt/src/lib.rt".into(),
        "pub struct Ticket{other:u64}".into(),
    );
    files.insert(
        "app/BUILD.bazel".into(),
        "rattle_binary(name='app', deps=['//dep','//alt:dep'])".into(),
    );
    assert_eq!(api(&files).skipped.len(), 2);
    let mut files = workspace();
    files.insert(
        "dep/BUILD.bazel".into(),
        "rattle_library(name='dep') rattle_library(name='dep.opt')".into(),
    );
    assert_eq!(api(&files).skipped.len(), 2);
}

#[test]
fn nested_module_roots_anchor_absolute_bazel_labels() {
    let mut files = workspace();
    files.extend(
        workspace()
            .into_iter()
            .map(|(p, s)| (format!("nested/{p}"), s)),
    );
    files.insert("nested/MODULE.bazel".into(), "module(name='nest')".into());
    files.insert(
        "nested/dep/src/lib.rt".into(),
        "pub struct Ticket{nested:u16}".into(),
    );
    let all = analyze_bazel_files(&files).unwrap();
    assert!(all["nested/app/src/api.rt"].functions[0].branches[0]
        .fields
        .contains_key("result.nested"));
    assert!(all["app/src/api.rt"].functions[0].branches[0]
        .fields
        .contains_key("result.field-0"));
}
