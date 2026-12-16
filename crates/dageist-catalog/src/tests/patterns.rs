//! What the catalogue says of the parameters that take a pattern, and that the entries that
//! hold them say it of the right ones.

use crate::{Kind, ParameterDefault, entries, entry};

#[test]
fn a_boolean_that_makes_a_pattern_a_literal_string_is_a_boolean_of_the_same_entry_with_a_default() {
    let mut seen = 0;
    for entry in entries() {
        for parameter in entry.parameters() {
            let Some(literal_parameter) = parameter.literal_parameter() else {
                continue;
            };
            // The separator of a split is an expression, which a string literal makes a pattern.
            let id = entry.id().as_str();
            assert!(
                parameter.kind() == Kind::Pattern
                    || (id == "Expr.str.split" && matches!(parameter.kind(), Kind::Expression(_))),
                "{id}"
            );
            let literal_parameter_entry = entry
                .parameters()
                .iter()
                .find(|other| other.name() == literal_parameter)
                .unwrap_or_else(|| {
                    panic!("{} has no flag {literal_parameter}", entry.id().as_str())
                });
            assert_eq!(
                literal_parameter_entry.kind(),
                Kind::Boolean,
                "{}",
                entry.id().as_str()
            );
            assert!(
                matches!(
                    literal_parameter_entry.default(),
                    ParameterDefault::Python(_)
                ),
                "{}",
                entry.id().as_str()
            );
            seen += 1;
        }
    }
    // `contains`, `count_matches`, `find`, `replace`, `replace_all` and `split`, which take
    // `literal`, and `name.replace`.
    assert_eq!(seen, 7);
}

#[test]
fn the_methods_that_take_literal_are_those_whose_pattern_it_makes_a_literal_string() {
    // The signatures of `api/polars/python.txt`: each method that takes `literal` has a pattern
    // that the Boolean makes a literal string, and no other method has a Boolean for it.
    for id in [
        "Expr.str.contains",
        "Expr.str.count_matches",
        "Expr.str.find",
        "Expr.str.replace",
        "Expr.str.replace_all",
        "Expr.name.replace",
    ] {
        let pattern = entry(id)
            .expect("an entry")
            .parameters()
            .iter()
            .find(|parameter| parameter.kind() == Kind::Pattern)
            .expect("a pattern");
        assert_eq!(pattern.literal_parameter(), Some("literal"), "{id}");
    }
    for id in [
        "Expr.str.extract",
        "Expr.str.extract_all",
        "Expr.str.extract_groups",
    ] {
        let pattern = entry(id)
            .expect("an entry")
            .parameters()
            .iter()
            .find(|parameter| parameter.kind() == Kind::Pattern)
            .expect("a pattern");
        assert_eq!(pattern.literal_parameter(), None, "{id}");
    }
}

#[test]
fn only_the_pattern_of_extract_groups_names_the_fields_of_what_a_method_gives() {
    let naming: Vec<&str> = entries()
        .iter()
        .filter(|entry| {
            entry
                .parameters()
                .iter()
                .any(|parameter| parameter.names_the_fields_of_the_result())
        })
        .map(|entry| entry.id().as_str())
        .collect();
    assert_eq!(naming, ["Expr.str.extract_groups"]);
}
