use crate::catalog::{Arguments, builder, builders::BUILDERS};
use dageist_catalog::{entries, entry};

#[test]
fn metadata_and_builders_are_a_sorted_bijection() {
    let declared: Vec<_> = entries()
        .iter()
        .map(|entry| (entry.id().as_str(), entry.kind()))
        .collect();
    let registered: Vec<_> = BUILDERS
        .iter()
        .map(|(id, native)| (*id, native.kind()))
        .collect();

    assert!(declared.windows(2).all(|pair| pair[0].0 < pair[1].0));
    assert!(registered.windows(2).all(|pair| pair[0].0 < pair[1].0));
    assert_eq!(declared, registered);
    for entry in entries() {
        assert_eq!(builder(&entry.id()).unwrap().kind(), entry.kind());
    }
}

#[test]
#[should_panic(expected = "undeclared builder parameter")]
fn an_absent_undeclared_read_still_fails_the_audit() {
    let entry = entry("Expr.abs").unwrap();
    let arguments = Arguments::new().audit_lookups(entry);
    let _ = arguments.get("undeclared");
}
