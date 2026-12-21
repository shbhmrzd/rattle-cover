//! Same pinned sources for the v0.13, v0.14 and current libraries.
//! Only the final experiment edits the source map. It never writes upstream.
#[path = "../src/inputs.rs"]
#[allow(dead_code)]
mod inputs;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Write},
};

const DIR: &str = "rattle/compiler/resolve/";
const INHERIT: &str = "src/scope/generics/inherited.rt";
const NAMED: &str = "src/scope/named_impl.rt";
const WITNESS: &str = "src/scope/witness.rt";

fn insert_clause(src: &mut String, name: &str, clause: &str) {
    let marker = format!(" fn {name}(");
    assert_eq!(src.matches(&marker).count(), 1);
    let start = src.find(&marker).unwrap();
    let body = start + src[start..].find("\n    {").unwrap();
    assert!(!src[start..body].contains("\n    fn "));
    src.insert_str(body, &format!(" ensures review {{ {clause} }}"));
}

fn trial(sources: &mut BTreeMap<String, String>) {
    let inherited = sources.get_mut(&format!("{DIR}{INHERIT}")).unwrap();
    insert_clause(inherited, "adopt", "self.new.inherited ≡ 0");
    insert_clause(
        inherited,
        "inherit",
        "self.new.inherited ≡ length self.new.parameters",
    );
    let named = sources.get_mut(&format!("{DIR}{NAMED}")).unwrap();
    let imports = "ghost { from RattleLemmas.Options use IfSome, OnSome };";
    assert_eq!(named.matches(imports).count(), 1);
    *named = named.replace(
        imports,
        "ghost { from RattleLemmas.Options use IfSome, IsSome, OnSome };",
    );
    insert_clause(named, "set_own_name", "IsSome self.new.own_name");
    let witness = sources.get_mut(&format!("{DIR}{WITNESS}")).unwrap();
    let imports = "ghost { from RattleLemmas.Results use IfOk };";
    assert_eq!(witness.matches(imports).count(), 1);
    *witness = witness.replace(
        imports,
        "ghost { from RattleLemmas.Results use IfOk, IfErr };",
    );
    insert_clause(
        witness,
        "ty_without",
        "IfErr result (λ _. (self.new.goals ≡ self.old.goals))",
    );
}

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
    for path in [
        "rattle/tests/errors/syntax.rt",
        "rattle/tests/errors/tests/unread_text.rt",
    ] {
        assert!(sources.remove(path).is_some());
    }
    let initial = v13::analyze_bazel_with_aliases(&sources, &aliases)?;
    let base = v14::analyze_bazel_with_aliases(&sources, &aliases)?;
    let mut targets = BTreeSet::new();
    assert!(initial.keys().eq(base.keys()));
    for (path, old) in initial {
        let new = &base[&path];
        assert_eq!(old.skipped, new.skipped);
        assert_eq!(old.functions.len(), new.functions.len());
        for (a, b) in old.functions.iter().zip(&new.functions) {
            assert_eq!(
                (&a.name, a.line, a.branches.len()),
                (&b.name, b.line, b.branches.len())
            );
            for (i, (x, y)) in a.branches.iter().zip(&b.branches).enumerate() {
                assert_eq!((&x.condition, x.line), (&y.condition, y.line));
                assert!(x.fields.keys().eq(y.fields.keys()));
                for (key, v) in &x.fields {
                    if v.label() == "unknown" && y.fields[key].label() == "unmentioned" {
                        assert!(targets.insert((
                            path.clone(),
                            a.name.clone(),
                            a.line,
                            i,
                            key.clone()
                        )));
                    }
                }
            }
        }
    }
    assert_eq!(targets.len(), 36630);
    let current = rattle_cover::analyze_bazel_with_aliases(&sources, &aliases)?;
    assert!(current.keys().eq(base.keys()));
    let mut total = 0;
    let mut out = io::BufWriter::new(io::stdout().lock());
    for (path, old) in base {
        let new = &current[&path];
        assert_eq!(old.skipped, new.skipped);
        assert_eq!(old.functions.len(), new.functions.len());
        for (a, b) in old.functions.iter().zip(&new.functions) {
            assert_eq!(
                (&a.name, a.line, a.branches.len()),
                (&b.name, b.line, b.branches.len())
            );
            for (x, y) in a.branches.iter().zip(&b.branches) {
                assert_eq!(
                    (&x.condition, x.line, &x.conditions),
                    (&y.condition, y.line, &y.conditions)
                );
                assert!(x
                    .fields
                    .iter()
                    .map(|(k, v)| (k, v.label()))
                    .eq(y.fields.iter().map(|(k, v)| (k, v.label()))));
                total += x.fields.len();
            }
            let rows = b.predicate_omissions().collect::<Vec<_>>();
            assert_eq!(
                rows.len(),
                b.resolved_unknowns
                    .get("unmentioned")
                    .copied()
                    .unwrap_or_default()
            );
            if rows.is_empty() {
                continue;
            }
            let old_gaps = a.triage();
            let new_gaps = b.triage();
            assert_eq!(old_gaps.len(), new_gaps.len());
            for (old, gap) in old_gaps.iter().zip(&new_gaps) {
                assert_eq!(
                    (old.field, old.condition, old.tier.label(), &old.suggestion),
                    (gap.field, gap.condition, gap.tier.label(), &gap.suggestion)
                );
            }
            for row in rows {
                let key = (
                    path.clone(),
                    row.function.clone(),
                    row.declaration_line,
                    row.outcome,
                    row.field.clone(),
                );
                assert_eq!(
                    b.branches[row.outcome].fields[&row.field].label(),
                    "unmentioned"
                );
                if targets.remove(&key) {
                    let a = row.assessment;
                    writeln!(
                        out,
                        "{path}\t{}\t{}\t{}\t{}\t{:?}\t{:?}\t{}",
                        row.function,
                        row.declaration_line,
                        row.outcome,
                        row.field,
                        a.status,
                        a.signal,
                        a.source_line.unwrap_or_default()
                    )
                    .unwrap();
                }
            }
        }
    }
    assert!(targets.is_empty());
    assert_eq!(total, 2443070);
    out.flush().unwrap();
    trial(&mut sources);
    let after = rattle_cover::analyze_bazel_with_aliases(&sources, &aliases)?;
    assert!(current.keys().eq(after.keys()));
    let mut delta = BTreeSet::new();
    for (path, old) in current {
        let new = &after[&path];
        assert_eq!(old.skipped, new.skipped);
        assert_eq!(old.functions.len(), new.functions.len());
        for (a, b) in old.functions.iter().zip(&new.functions) {
            assert_eq!(
                (&a.name, a.line, a.branches.len()),
                (&b.name, b.line, b.branches.len())
            );
            for (x, y) in a.branches.iter().zip(&b.branches) {
                assert_eq!((&x.condition, x.line), (&y.condition, y.line));
                assert!(x.fields.keys().eq(y.fields.keys()));
                for (k, v) in &x.fields {
                    if *v != y.fields[k] || x.conditions.get(k) != y.conditions.get(k) {
                        eprintln!(
                            "trial {path} {} {k} {} {} {:?}",
                            a.name,
                            v.label(),
                            y.fields[k].label(),
                            y.conditions.get(k)
                        );
                        assert_eq!(v.label(), "unmentioned");
                        assert!(
                            path == format!("{DIR}{INHERIT}")
                                || path == format!("{DIR}{WITNESS}")
                                || path == format!("{DIR}{NAMED}")
                        );
                        assert!(delta.insert((a.name.clone(), k.clone(), y.fields[k].label())));
                    }
                }
            }
        }
    }
    let expected = [
        ("Scope::inherit", "self.new.inherited", "mentioned"),
        ("Scope::inherit", "self.new.parameters", "mentioned"),
        ("Scope::adopt", "self.new.inherited", "equality"),
        ("Scope::set_own_name", "self.new.own_name", "mentioned"),
        ("Scope::ty_without", "self.new.goals", "mentioned"),
    ]
    .map(|(f, k, v)| (f.to_string(), k.to_string(), v));
    assert_eq!(delta, BTreeSet::from(expected));
    eprintln!(
        "Matched {total} field/outcome keys, tested {} changes in memory",
        delta.len()
    );
    Ok(())
}
