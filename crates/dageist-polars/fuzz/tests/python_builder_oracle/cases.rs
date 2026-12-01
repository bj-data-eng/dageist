//! One small, ordered fixture per selected catalogue entry.

use dageist_catalog::{Dtypes, Entry, EntryKind, Kind};
use dageist_polars_fuzz::{
    axes, doc,
    judge::{Case, Connections},
    literals::Written,
    world::World,
};
use polars::prelude::DataFrame;
use serde_json::{Value, json};

use super::Fixture;

pub(super) const EXTRA_COLUMNS: &[&str] = &["Int64", "Float64"];

const INTEGER_METHODS: &[&str] = &[
    "Expr.add",
    "Expr.eq",
    "Expr.eq_missing",
    "Expr.first",
    "Expr.is_not_null",
    "Expr.is_null",
    "Expr.last",
    "Expr.max",
    "Expr.min",
    "Expr.mul",
    "Expr.neg",
    "Expr.sub",
];

fn make_fixture(
    source: &DataFrame,
    entry: &'static str,
    id: &'static str,
    arguments: Value,
    calls: impl IntoIterator<Item = &'static str>,
) -> Fixture {
    Fixture {
        id,
        case: Case::of_step(entry, arguments, source.clone(), Connections::new())
            .unwrap_or_else(|error| panic!("invalid Python fixture for {id}: {error}")),
        calls: calls.into_iter().chain([entry]).collect(),
        refused_on_rows: false,
    }
}

fn frame(source: &DataFrame, id: &'static str, arguments: Value) -> Fixture {
    make_fixture(source, id, id, arguments, [])
}

fn selected(
    source: &DataFrame,
    id: &'static str,
    receiver: &str,
    method: Value,
    calls: impl IntoIterator<Item = &'static str>,
) -> Fixture {
    let expression = doc::column_then(receiver, vec![method]);
    make_fixture(
        source,
        "LazyFrame.select",
        id,
        json!({ "exprs": doc::many(vec![expression]) }),
        calls.into_iter().chain(["polars.col", id]),
    )
}

pub(super) fn positives(source: &DataFrame) -> Vec<Fixture> {
    use dageist_catalog::Applies;

    let world = World::get();
    let integer = world.column("Int64");
    let float = world.column("Float64");
    let entries = axes::entries("expression method", Applies::Expression);
    let mut cases = vec![
        frame(source, "LazyFrame.drop_nulls", json!({})),
        make_fixture(
            source,
            "LazyFrame.filter",
            "LazyFrame.filter",
            json!({ "predicates": doc::many(vec![doc::column("f")]) }),
            ["polars.col"],
        ),
        frame(source, "LazyFrame.head", json!({ "n": doc::integer(2) })),
        frame(source, "LazyFrame.reverse", json!({})),
        frame(source, "LazyFrame.tail", json!({ "n": doc::integer(2) })),
    ];

    for &id in INTEGER_METHODS {
        let entry = entries
            .get(id)
            .expect("the selected method is an expression");
        let method = axes::call_of(entry, Some(integer))
            .unwrap_or_else(|error| panic!("no small integer fixture for {id}: {error}"));
        cases.push(selected(source, id, &integer.name, method, []));
    }

    for (id, receiver) in [
        ("Expr.not_", "f"),
        ("Expr.sqrt", float.name.as_str()),
        ("Expr.str.to_uppercase", "k"),
    ] {
        cases.push(selected(source, id, receiver, doc::call(id, json!({})), []));
    }
    cases.push(selected(
        source,
        "Expr.xor",
        "f",
        doc::call(
            "Expr.xor",
            json!({ "other": Written::Flag(true).expression(None) }),
        ),
        [],
    ));
    for (id, parameter) in [
        ("Expr.str.ends_with", "suffix"),
        ("Expr.str.starts_with", "prefix"),
    ] {
        cases.push(selected(
            source,
            id,
            "k",
            doc::call(id, json!({ (parameter): doc::text("a") })),
            ["polars.lit"],
        ));
    }
    cases
}

pub(super) fn awaiting(entry: &Entry) -> Option<&'static str> {
    let required = entry
        .parameters()
        .iter()
        .filter(|parameter| parameter.is_needed())
        .find_map(|parameter| {
            Some(match parameter.kind() {
                Kind::Table => "add a named input table to the shared fixture",
                Kind::Path => "add a fixture with a bounded local file and isolate its effects",
                Kind::Pairs(..) => "add a bounded typed keyword-pair fixture",
                Kind::Duration => "add a fixture and typed result for the duration parameter",
                Kind::TimeZone => {
                    "add a fixture with an explicit timezone and typed temporal result"
                }
                _ => return None,
            })
        });
    if let Some(reason) = required {
        return Some(reason);
    }

    match entry.kind() {
        EntryKind::Grouping | EntryKind::GroupedStep | EntryKind::GroupedEnd => {
            Some("add a complete grouped chain with deterministic key and row order")
        }
        EntryKind::Condition | EntryKind::ConditionStep | EntryKind::ConditionEnd => {
            Some("add a complete conditional expression with both branch values represented")
        }
        EntryKind::Expression
            if !entry.accepts().is_empty()
                && entry.accepts().iter().all(|dtype| {
                    matches!(
                        dtype,
                        Dtypes::Temporal
                            | Dtypes::Date
                            | Dtypes::Datetime
                            | Dtypes::Time
                            | Dtypes::Duration
                            | Dtypes::List
                            | Dtypes::Array
                            | Dtypes::Struct
                    )
                }) =>
        {
            Some("extend the typed transfer for a supported receiver before adding this method")
        }
        _ => None,
    }
}
