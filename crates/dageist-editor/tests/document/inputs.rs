//! The identity, typed facts and origin of document inputs.

use crate::support::{fixture_engine, schema};
use dageist_catalog::allowed::{describe_columns, dtype_name};
use dageist_engine_contract::{
    ColumnDescription, Dtype, DuplicateInput, InputBinding, InputFacts, Inputs, ListOrigin, Origin,
    RequestContext, Scalar, ScalarValue, TimeUnit,
};

#[test]
fn a_name_belongs_to_one_input_whatever_its_kind() {
    let table = || fixture_engine().frame(schema([("a", Dtype::Int64)]));
    let value = || Scalar::new(Dtype::Int64, ScalarValue::Integer(1)).expect("a whole number");
    let list = || fixture_engine().column(Dtype::Int64);

    let mut inputs = Inputs::new();
    inputs
        .add_frame("taken", "Node", &table())
        .expect("a table");
    for result in [
        inputs.add_frame("taken", "Node", &table()),
        inputs.add_parameter("taken", value()),
        inputs.add_list("taken", ListOrigin::Parameter, list()),
    ] {
        assert_eq!(result, Err(DuplicateInput("taken".to_owned())));
    }
    inputs.add_parameter("value", value()).expect("a value");
    inputs
        .add_list("list", ListOrigin::Parameter, list())
        .expect("a list");
    assert_eq!(
        inputs.add_frame("value", "Node", &table()),
        Err(DuplicateInput("value".to_owned()))
    );
    assert!(
        DuplicateInput("taken".to_owned())
            .to_string()
            .contains("taken")
    );
}

/// A column as its accessors give it.
fn shown(columns: &[ColumnDescription]) -> Vec<(&str, &str)> {
    columns
        .iter()
        .map(|column| (column.name(), column.dtype()))
        .collect()
}

#[test]
fn inputs_describe_themselves_by_name_kind_and_short_dtype_from_neutral_facts() {
    let when = Dtype::Datetime(TimeUnit::Microseconds, None);
    let mut inputs = Inputs::new();
    inputs
        .add_frame(
            "sla",
            "SLA by step",
            &fixture_engine().frame(schema([("step", Dtype::String), ("days", Dtype::Int64)])),
        )
        .expect("a table");
    inputs
        .add_frame(
            "events",
            "Events",
            &fixture_engine().frame(schema([("at", when.clone())])),
        )
        .expect("a table");
    inputs
        .add_parameter(
            "cutoff",
            Scalar::new(Dtype::Int64, ScalarValue::Integer(1)).expect("a whole number"),
        )
        .expect("a value");
    inputs
        .add_parameter(
            "as_of",
            Scalar::new(when, ScalarValue::Datetime(0)).expect("a datetime"),
        )
        .expect("a value");
    inputs
        .add_list(
            "holidays",
            ListOrigin::Column {
                node: "Calendar".to_owned(),
                column: "date".to_owned(),
            },
            fixture_engine().column(Dtype::Date),
        )
        .expect("a list");

    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let facts = inputs.facts(fixture_engine(), &request);
    let summary: Vec<(&str, String)> = inputs
        .iter()
        .map(|(name, _, binding)| {
            let what = match binding {
                InputBinding::Table(_) => {
                    let table = facts
                        .table_schema(name)
                        .expect("a schema reply")
                        .expect("a table");
                    format!("table {:?}", shown(&describe_columns(&table)))
                }
                InputBinding::Value(value) => format!("value {}", dtype_name(value.dtype())),
                InputBinding::List(values) => format!("list {}", dtype_name(values.dtype())),
            };
            (name, what)
        })
        .collect();
    // In the order of the names, with a dtype as its short name: a time unit
    // is spelled out and not Polars' own `datetime[μs]`.
    assert_eq!(
        summary,
        [
            ("as_of", "value Datetime(us)".to_owned()),
            ("cutoff", "value Int64".to_owned()),
            ("events", r#"table [("at", "Datetime(us)")]"#.to_owned()),
            ("holidays", "list Date".to_owned()),
            (
                "sla",
                r#"table [("step", "String"), ("days", "Int64")]"#.to_owned()
            ),
        ]
    );
}

#[test]
fn an_input_says_what_supplies_it_to_the_node() {
    let mut inputs = Inputs::new();
    inputs
        .add_frame(
            "sla",
            "SLA by step",
            &fixture_engine().frame(schema([("a", Dtype::Int64)])),
        )
        .expect("a table");
    inputs
        .add_parameter(
            "cutoff",
            Scalar::new(Dtype::Int64, ScalarValue::Integer(1)).expect("a whole number"),
        )
        .expect("a value");
    inputs
        .add_list(
            "holidays",
            ListOrigin::Column {
                node: "Calendar".to_owned(),
                column: "date".to_owned(),
            },
            fixture_engine().column(Dtype::Date),
        )
        .expect("a list");
    let origins: Vec<(&str, Origin)> = inputs
        .iter()
        .map(|(name, origin, _)| (name, origin.clone()))
        .collect();
    assert_eq!(
        origins,
        [
            ("cutoff", Origin::Parameter),
            (
                "holidays",
                Origin::Column {
                    node: "Calendar".to_owned(),
                    column: "date".to_owned()
                }
            ),
            ("sla", Origin::Node("SLA by step".to_owned())),
        ]
    );
}

#[test]
fn no_inputs_have_no_named_bindings() {
    let inputs = Inputs::new();
    assert!(inputs.iter().next().is_none());
    assert!(inputs.get("absent").is_none());
}
