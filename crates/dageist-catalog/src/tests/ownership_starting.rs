//! Metadata controls for the editor's omitted arguments and starting options.

use crate::{DefaultValue, Kind, Parameter, ParameterDefault, entry};

fn parameter(entry_id: &str, name: &str) -> &'static Parameter {
    entry(entry_id)
        .expect("a catalogue entry")
        .parameters()
        .iter()
        .find(|parameter| parameter.name() == name)
        .expect("a declared parameter")
}

#[test]
fn starter_defaults_are_catalogue_metadata() {
    for (entry_id, name, expected) in [
        ("LazyFrame.sort", "descending", DefaultValue::Boolean(false)),
        (
            "LazyFrame.join",
            "allow_parallel",
            DefaultValue::Boolean(true),
        ),
        (
            "LazyFrame.join",
            "how",
            DefaultValue::String("inner".to_owned()),
        ),
        (
            "LazyFrame.join",
            "validate",
            DefaultValue::String("m:m".to_owned()),
        ),
        (
            "LazyFrame.join",
            "suffix",
            DefaultValue::String("_right".to_owned()),
        ),
        ("Expr.shift", "n", DefaultValue::Integer(1)),
        ("LazyFrame.join", "coalesce", DefaultValue::Unset),
        ("LazyFrame.join", "maintain_order", DefaultValue::Unset),
        ("LazyFrame.join", "left_on", DefaultValue::Unset),
        ("LazyFrame.join", "other", DefaultValue::Required),
        ("LazyFrame.head", "n", DefaultValue::Integer(5)),
        ("LazyFrame.limit", "n", DefaultValue::Integer(5)),
        ("LazyFrame.tail", "n", DefaultValue::Integer(5)),
        (
            "LazyFrame.with_row_index",
            "name",
            DefaultValue::String("index".to_owned()),
        ),
        (
            "LazyFrame.with_row_index",
            "offset",
            DefaultValue::Integer(0),
        ),
        ("LazyFrame.drop", "strict", DefaultValue::Boolean(true)),
        ("LazyFrame.slice", "offset", DefaultValue::Required),
        ("LazyFrame.slice", "length", DefaultValue::Unset),
        ("LazyFrame.gather_every", "n", DefaultValue::Required),
        ("LazyFrame.gather_every", "offset", DefaultValue::Integer(0)),
        ("LazyFrame.fill_nan", "value", DefaultValue::Required),
        ("LazyFrame.drop_nulls", "subset", DefaultValue::Unset),
    ] {
        assert_eq!(
            parameter(entry_id, name).default().value(),
            expected,
            "{entry_id}.{name}"
        );
    }
}

#[test]
fn an_omittable_option_still_declares_the_choices_it_can_be_given() {
    let how = parameter("LazyFrame.join", "how");
    assert_eq!(how.default(), ParameterDefault::Python("'inner'"));
    assert!(matches!(how.kind(), Kind::Choice(words) if words.contains(&"left")));

    let order = parameter("LazyFrame.join", "maintain_order");
    assert_eq!(order.default(), ParameterDefault::Python("None"));
    assert!(matches!(order.kind(), Kind::Choice(words) if words.contains(&"none")));

    let coalesce = parameter("LazyFrame.join", "coalesce");
    assert_eq!(coalesce.default(), ParameterDefault::Python("None"));
    assert_eq!(coalesce.kind(), Kind::Boolean);
}
