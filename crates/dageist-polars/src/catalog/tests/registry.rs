use crate::catalog::{Arguments, builder, builders::BUILDERS, builders::LIST_LOOKUPS, list_lookup};
use dageist_catalog::{Kind, entries, entry};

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

#[test]
fn each_list_lookup_names_an_entry_whose_parameter_holds_the_list_as_an_expression() {
    let ids: Vec<&str> = LIST_LOOKUPS.iter().map(|(id, _)| *id).collect();
    assert!(ids.is_sorted());
    for &(id, parameter) in LIST_LOOKUPS {
        let found = entry(id).unwrap_or_else(|| panic!("{id} is an entry of the catalogue"));
        let held = found
            .parameters()
            .iter()
            .find(|held| held.name() == parameter)
            .unwrap_or_else(|| panic!("{id} has a parameter {parameter}"));
        assert!(
            matches!(held.kind(), Kind::Expression(_)),
            "{id}: {parameter}"
        );
        assert_eq!(list_lookup(&found.id()), Some(parameter));
    }
    for entry in entries() {
        assert_eq!(
            list_lookup(&entry.id()).is_some(),
            LIST_LOOKUPS
                .iter()
                .any(|(id, _)| *id == entry.id().as_str())
        );
    }
}
