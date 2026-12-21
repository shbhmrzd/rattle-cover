//! Link both release libraries into one process to compare actual field keys.
//! Built by check_guards.py with the same Rust toolchain as both libraries.
#[path = "../src/inputs.rs"]
#[allow(dead_code)]
mod inputs;

use std::collections::BTreeMap;
use std::io::{self, Write};

fn main() -> Result<(), String> {
    let rev = std::env::args().nth(1).expect("supply revision");
    let (mut sources, aliases, _) = inputs::inventory_sources(
        &rev,
        true,
        inputs::Scope {
            bazel: true,
            specs: true,
        },
    )?;
    // The full surveys must independently report exactly these negative tests.
    for path in [
        "rattle/tests/errors/syntax.rt",
        "rattle/tests/errors/tests/unread_text.rt",
    ] {
        assert!(sources.remove(path).is_some());
    }
    let before = baseline::analyze_bazel_with_aliases(&sources, &aliases)?;
    let after = rattle_cover::analyze_bazel_with_aliases(&sources, &aliases)?;
    assert!(before.keys().eq(after.keys()));
    let mut out = io::BufWriter::new(io::stdout().lock());
    for (path, old) in before {
        let new = &after[&path];
        assert_eq!(old.skipped, new.skipped, "{path}");
        assert_eq!(old.functions.len(), new.functions.len(), "{path}");
        for (a, b) in old.functions.iter().zip(&new.functions) {
            assert_eq!((&a.name, a.line), (&b.name, b.line), "{path}");
            assert_eq!(a.branches.len(), b.branches.len(), "{path}");
            let mut transitions = BTreeMap::new();
            for (x, y) in a.branches.iter().zip(&b.branches) {
                assert_eq!((&x.condition, x.line), (&y.condition, y.line), "{path}");
                assert!(x.fields.keys().eq(y.fields.keys()), "{path}");
                for (key, v) in &x.fields {
                    let new = y.fields[key].label();
                    assert_eq!(
                        new == "conditional",
                        y.conditions.get(key).is_some_and(|g| !g.is_empty()),
                        "{path} {key}"
                    );
                    if v.label() == "conditional" && new == "conditional" {
                        assert!(
                            x.conditions[key].is_subset(&y.conditions[key]),
                            "{path} {key}"
                        );
                    }
                    let state = !key.starts_with("result.") && key.split('.').nth(1) == Some("new");
                    *transitions.entry((v.label(), new, state)).or_insert(0usize) += 1;
                }
            }
            for ((from, to, state), count) in transitions {
                writeln!(
                    out,
                    "{path}\t{}\t{}\t{from}\t{to}\t{state}\t{count}",
                    a.name, a.line
                )
                .unwrap();
            }
        }
    }
    out.flush().map_err(|e| e.to_string())
}
