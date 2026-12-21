use rattle_cover::{analyze_bazel_files, Evidence::*};
use std::collections::BTreeMap;
#[test]
fn public_reexports_require_a_unique_visible_destination() {
    let mut files = BTreeMap::from([
        ("BUILD.bazel".into(), "rattle_library(name='demo')".into()),
        (
            "src/lib.rt".into(),
            "pub struct Pair { a:u8, b:u8 } fn f(x:&mut Pair) ensures { specs.Valid x.new } {}"
                .into(),
        ),
        (
            "specs/Step.antt".into(),
            "pub Check : Pair → Type 0\nCheck p = Good p.a".into(),
        ),
    ]);
    let mut get = |public: &str| {
        files.insert("specs/Lib.antt".into(), public.into());
        analyze_bazel_files(&files).unwrap()["src/lib.rt"].functions[0].branches[0].fields
            ["x.new.a"]
    };
    let exported = "pub from Rattle.demo.specs.Step use Check as Valid";
    assert_eq!(get(&format!("pub mod Step\n{exported}")), Mentioned);
    assert_eq!(get(exported), Unknown);
    assert_eq!(
        get(&format!("pub mod Step\n{exported}\n{exported}")),
        Unknown
    );
    assert_eq!(
        get(&format!(
            "pub mod Step\n{exported}\npub Valid : Pair → Type 0\nValid p = Good p.b"
        )),
        Unknown
    );
    assert_eq!(
        get("pub mod Step\nfrom Rattle.demo.specs.Step use Check as Valid"),
        Unknown
    );
}
