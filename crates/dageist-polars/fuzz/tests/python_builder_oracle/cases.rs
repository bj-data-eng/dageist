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

use super::{Expected, Fixture};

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
        expected: Expected::NonemptyRows,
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

fn ordered_grouping(source: &DataFrame) -> Fixture {
    let sum = doc::column_then("m", vec![doc::call("Expr.sum", json!({}))]);
    let aggregate = doc::call(
        "LazyGroupBy.agg",
        json!({ "named_aggs": doc::named(vec![("total", sum)]) }),
    );
    Fixture {
        id: "ordered-group-sum",
        case: Case::of_grouping(
            json!({
                "by": doc::many(vec![doc::column("k")]),
                "maintain_order": doc::boolean(true),
            }),
            vec![aggregate],
            source.clone(),
            Connections::new(),
        )
        .expect("the ordered group fixture is a complete document"),
        calls: [
            "LazyFrame.group_by",
            "LazyGroupBy.agg",
            "polars.col",
            "Expr.sum",
        ]
        .into_iter()
        .collect(),
        expected: Expected::NonemptyRows,
    }
}

fn complete_condition(source: &DataFrame) -> Fixture {
    let branch = doc::expression_from(
        doc::call(
            "polars.when",
            json!({ "predicates": doc::many(vec![doc::column("f")]) }),
        ),
        vec![
            doc::call("When.then", json!({ "statement": doc::column("n") })),
            doc::call("Then.otherwise", json!({ "statement": doc::column("m") })),
        ],
    );
    make_fixture(
        source,
        "LazyFrame.select",
        "condition-with-default",
        json!({ "exprs": doc::many(vec![branch]) }),
        ["polars.when", "When.then", "Then.otherwise", "polars.col"],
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
            json!({ "other": Written::Boolean(true).expression(None) }),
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
            doc::call(id, json!({ (parameter): doc::string_literal("a") })),
            ["polars.lit"],
        ));
    }
    cases.extend([ordered_grouping(source), complete_condition(source)]);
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

    let chosen_limit = match entry.id().as_str() {
        "LazyGroupBy.having" => {
            "the grouped sample checks ordered aggregation; add a predicate that removes one group"
        }
        "LazyGroupBy.all" => {
            "the grouped sample returns scalars; add typed list rows for an all-values group"
        }
        "LazyGroupBy.len" | "LazyGroupBy.n_unique" => {
            "the grouped sample returns Int64 sums; add UInt32 result coverage on unequal groups"
        }
        _ => match entry.kind() {
            EntryKind::Grouping | EntryKind::GroupedStep | EntryKind::GroupedEnd => {
                "the sample uses ordered groups with a summed expression; add this call on unequal groups and check member order"
            }
            EntryKind::Condition | EntryKind::ConditionStep | EntryKind::ConditionEnd => {
                "the sample uses one condition with a default branch; add a chained condition that reaches each branch"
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
                "extend the typed transfer for a supported receiver before adding this method"
            }
            EntryKind::Expression => {
                "the scalar sample selects arithmetic, comparison, null, Boolean and string methods; add this method on a matching nullable receiver"
            }
            EntryKind::Frame => {
                "the frame sample selects projection, filtering and ordered subsets; add this operation on a small table with explicit row identity"
            }
            EntryKind::Function => {
                "the sample of root functions uses column and literal roots; add a direct call with typed arguments and bounded rows"
            }
            EntryKind::Reader => {
                "the sample transfers tables and reads no file; add a reader on a written file"
            }
            EntryKind::Writer => {
                "the sample transfers tables and writes no file; add a writer of a file and read it back"
            }
        },
    };
    Some(chosen_limit)
}
