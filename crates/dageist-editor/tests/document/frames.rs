//! What the walk decides about the column kinds a frame operation examines.

use dageist_editor::document::Document;
use dageist_engine_contract::{Dtype, Inputs, RefusalSource, Stage, TimeZonePolicy};
use serde_json::{Value, json};

use crate::support::{RequestContext, call, chain, document, engine_context, field, schema, step};

fn columns(names: &[&str]) -> Value {
    json!({ "columns": names })
}

fn one(entry: &str, arguments: Value) -> String {
    document(vec![step("s", entry, arguments)])
}

/// What the tables say of the one step of `text` on the table, before any row is read.
fn walked(text: &str) -> dageist_editor::document::Walk {
    walked_over(
        text,
        &schema([
            ("a", Dtype::Int64),
            ("f", Dtype::Float64),
            ("s", Dtype::String),
        ]),
    )
}

fn walked_over(
    text: &str,
    source: &dageist_engine_contract::Schema,
) -> dageist_editor::document::Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    let document = Document::read(text, TimeZonePolicy::Validate).expect("a document");
    document.steps()[0]
        .walk(
            0,
            source,
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the in-process engine answers")
}

#[test]
fn the_walk_refuses_a_column_drop_nans_looks_at_where_a_test_for_a_nan_is_refused() {
    let looking_at = |names: &[&str]| {
        walked(&one(
            "LazyFrame.drop_nans",
            json!({ "subset": columns(names) }),
        ))
    };
    // `is_nan` of text is refused when the rows run, which the tables say of it as Python Polars
    // does of the step: `is_nan operation not supported for dtype str`.
    let walk = looking_at(&["a", "s"]);
    let refusal = walk.refusal().expect("a text column is refused");
    assert_eq!(refusal.place().to_string(), "step \"s\", subset");
    assert_eq!(
        refusal.refusal().source(),
        RefusalSource::Polars(Stage::Rows)
    );
    assert_eq!(
        refusal.refusal().reason(),
        "`is_nan` operation not supported for dtype `str`"
    );
    // A whole number and a float hold no NaN, or may, and are accepted, as is a table of no name.
    assert!(looking_at(&["a", "f"]).refusal().is_none());
    assert!(
        walked(&one("LazyFrame.drop_nans", json!({})))
            .refusal()
            .is_none()
    );
    // The other steps that look at columns refuse none by their dtype.
    assert!(
        walked(&one(
            "LazyFrame.drop_nulls",
            json!({ "subset": columns(&["s"]) })
        ))
        .refusal()
        .is_none()
    );
}

fn share(literal: Value) -> Value {
    chain(call("polars.lit", json!({ "value": literal })), vec![])
}

fn quantile(share: Value) -> String {
    one("LazyFrame.quantile", json!({ "quantile": share }))
}

/// Polars reads the share of `quantile` once for each column it computes a quantile of, and for
/// none where every column is a flag, text, a null or nested.
#[test]
fn the_walk_reads_the_share_of_a_frames_quantile_for_the_columns_polars_computes() {
    let number = share(json!({ "float": 0.5 }));
    assert!(walked(&quantile(number.clone())).refusal().is_none());
    // A text is no share, for the whole number and the float that Polars computes a quantile of.
    let walk = walked(&quantile(share(json!({ "string": "x" }))));
    let refusal = walk.refusal().expect("a text share is refused");
    assert_eq!(refusal.place().to_string(), "step \"s\", quantile");
    assert_eq!(
        refusal.refusal().source(),
        RefusalSource::Polars(Stage::Schema)
    );
    assert!(
        refusal.refusal().reason().contains("numeric"),
        "{}",
        refusal.refusal().reason()
    );
    assert!(
        walked(&quantile(share(json!({ "flag": true }))))
            .refusal()
            .is_some()
    );
    // The column itself is the rows, where one value is wanted.
    assert!(walked(&quantile(field("a"))).refusal().is_some());
    // Where no column is one Polars computes a quantile of, the share is read for none.
    let texts = schema([("s", Dtype::String), ("b", Dtype::Boolean)]);
    for text in [
        quantile(share(json!({ "string": "x" }))),
        quantile(share(json!({ "float": 7.5 }))),
        quantile(field("s")),
    ] {
        assert!(walked_over(&text, &texts).refusal().is_none(), "{text}");
    }
    // The interpolation is one of the six words, and the step takes no other option.
    let linear = one(
        "LazyFrame.quantile",
        json!({ "quantile": number, "interpolation": { "choice": "linear" } }),
    );
    assert!(walked(&linear).refusal().is_none());
}

fn whole(value: i64) -> Value {
    share(json!({ "integer": value }))
}

/// Python runs the method of an expression of `shift` over every column, so the walk asks the tables
/// of `Expr.shift` for each column with the count and the fill the step is given, and refuses where
/// the method does, at the argument of the step.
#[test]
fn the_walk_judges_the_count_and_the_fill_of_a_shift_for_each_column() {
    let shifted = |given: Value| walked(&one("LazyFrame.shift", given));
    assert!(shifted(json!({})).refusal().is_none());
    assert!(shifted(json!({ "n": whole(2) })).refusal().is_none());
    // The fill is one value, which a column is not.
    let walk = shifted(json!({ "fill_value": field("a") }));
    let refusal = walk.refusal().expect("a column fill is refused");
    assert_eq!(refusal.place().to_string(), "step \"s\"");
    assert!(matches!(refusal.refusal().source(), RefusalSource::Rule(_)));
    // The count is one value too.
    assert!(shifted(json!({ "n": field("a") })).refusal().is_some());
}

/// A literal of `value`, given the dtype `word` where it is one.
fn literal(value: Value, word: Option<&str>) -> Value {
    let mut arguments = json!({ "value": value });
    if let Some(word) = word {
        arguments["dtype"] = json!({ "dtype": word });
    }
    chain(call("polars.lit", arguments), vec![])
}

/// Whether the walk of `LazyFrame.fill_null` of `value`, with `matches_supertype` as given, asks the
/// tables of `Expr.fill_null` of the column of `dtype`, which a refusal at the step shows where the
/// tables refuse the value beside the dtype: a date has no supertype with a flag, and a list is
/// filled with no number.
fn fills(value: Value, supertype: Option<bool>, dtype: Dtype) -> bool {
    let mut given = json!({ "value": value });
    if let Some(supertype) = supertype {
        given["matches_supertype"] = json!({ "flag": supertype });
    }
    let refusal = walked_over(&one("LazyFrame.fill_null", given), &schema([("c", dtype)]))
        .refusal()
        .map(|found| found.place().to_string());
    match refusal.as_deref() {
        None => false,
        Some("step \"s\"") => true,
        other => panic!("refused somewhere else: {other:?}"),
    }
}

/// Python fills the columns of the dtypes that the Python type of a number or a flag written alone
/// lists, and every column where the value is an expression or a strategy is given: so a number
/// written alone is asked of no list and a flag of no date, and the same value given a dtype, which
/// Python reads as an expression, is asked of the column and refused beside it.
#[test]
fn the_walk_asks_a_fill_of_the_columns_python_fills() {
    let list = || Dtype::List(Box::new(Dtype::Int64));
    for supertype in [None, Some(true), Some(false)] {
        for (value, dtype, column) in [
            (json!({ "integer": 0 }), "Int64", list()),
            (json!({ "float": 0.5 }), "Float64", list()),
            (json!({ "flag": true }), "Boolean", Dtype::Date),
        ] {
            assert!(
                !fills(literal(value.clone(), None), supertype, column.clone()),
                "{value} written alone fills no {column:?}"
            );
            assert!(
                fills(
                    literal(value.clone(), Some(dtype)),
                    supertype,
                    column.clone()
                ),
                "{value} given {dtype} is an expression and fills the {column:?}"
            );
        }
    }
    // Which numbers' columns a bare number fills is the pick the catalogue tests, and the grids of the
    // dtypes hold to Polars; a table of numbers takes the number written or given a dtype.
    let numbers = schema([
        ("a", Dtype::Int64),
        ("f", Dtype::Float64),
        ("n", Dtype::Null),
    ]);
    for value in [
        literal(json!({ "integer": 0 }), None),
        literal(json!({ "float": 0.5 }), None),
        literal(json!({ "integer": 0 }), Some("Int64")),
    ] {
        let walk = walked_over(
            &one("LazyFrame.fill_null", json!({ "value": value })),
            &numbers,
        );
        assert!(walk.refusal().is_none());
    }
    // A strategy fills every column, and a column that Polars cannot fill by it is refused at the step.
    let by = |word: &str, source: &dageist_engine_contract::Schema| {
        walked_over(
            &one(
                "LazyFrame.fill_null",
                json!({ "strategy": { "choice": word } }),
            ),
            source,
        )
    };
    assert!(by("forward", &numbers).refusal().is_none());
    let refusal = by("mean", &schema([("s", Dtype::String)]))
        .refusal()
        .map(|found| found.place().to_string());
    assert_eq!(refusal.as_deref(), Some("step \"s\""));
    // Dates have a mean, as a column of dates is filled by it.
    let dates = schema([("a", Dtype::Date), ("b", Dtype::Date)]);
    assert!(by("mean", &dates).refusal().is_none());
}

/// The rule a refusal of the step comes from, and the place it is at.
fn rule_of(walk: &dageist_editor::document::Walk) -> Option<(String, String)> {
    walk.refusal().map(|found| {
        let name = match found.refusal().source() {
            RefusalSource::Rule(rule) => rule.name().to_owned(),
            other => format!("{other:?}"),
        };
        (name, found.place().to_string())
    })
}

#[test]
fn a_fill_null_is_given_a_value_or_a_strategy_and_a_limit_only_beside_a_direction() {
    let zero = || literal(json!({ "integer": 0 }), None);
    let refused = |given: Value| rule_of(&walked(&one("LazyFrame.fill_null", given)));
    let both = refused(json!({ "value": zero(), "strategy": { "choice": "forward" } }));
    assert_eq!(
        both,
        Some((
            "fill-null-takes-a-value-or-a-strategy".to_owned(),
            "step \"s\", strategy".to_owned()
        ))
    );
    let neither = refused(json!({}));
    assert_eq!(
        neither.as_ref().map(|found| found.0.as_str()),
        Some("fill-null-takes-a-value-or-a-strategy")
    );
    // A limit alone is neither a value nor a strategy.
    assert_eq!(
        refused(json!({ "limit": { "integer": 1 } }))
            .as_ref()
            .map(|found| found.0.as_str()),
        Some("fill-null-takes-a-value-or-a-strategy")
    );
    // A limit beside a value or a strategy that has no direction.
    for given in [
        json!({ "value": zero(), "limit": { "integer": 1 } }),
        json!({ "strategy": { "choice": "min" }, "limit": { "integer": 1 } }),
    ] {
        assert_eq!(
            refused(given).as_ref().map(|found| found.0.as_str()),
            Some("fill-null-limit-needs-a-direction")
        );
    }
    for word in ["forward", "backward"] {
        assert_eq!(
            refused(json!({ "strategy": { "choice": word }, "limit": { "integer": 1 } })),
            None
        );
    }
    // The method of an expression holds the same rules.
    let selected = |method: Value| {
        rule_of(&walked(&one(
            "LazyFrame.select",
            json!({ "exprs": { "many": [chain(call("polars.col", json!({ "name": columns(&["a"]) })), vec![method])] } }),
        )))
        .map(|found| found.0)
    };
    assert_eq!(
        selected(call(
            "Expr.fill_null",
            json!({ "value": zero(), "strategy": { "choice": "forward" } })
        ))
        .as_deref(),
        Some("fill-null-takes-a-value-or-a-strategy")
    );
    assert_eq!(
        selected(call(
            "Expr.fill_null",
            json!({ "value": zero(), "limit": { "integer": 1 } })
        ))
        .as_deref(),
        Some("fill-null-limit-needs-a-direction")
    );
    assert_eq!(
        selected(call(
            "Expr.fill_null",
            json!({ "strategy": { "choice": "forward" } })
        )),
        None
    );
}

#[test]
fn a_shift_of_a_nested_or_unclassified_column_is_filled_with_text_or_nothing() {
    let nested = [
        ("a list", Dtype::List(Box::new(Dtype::Int64))),
        ("an array", Dtype::Array(Box::new(Dtype::Int64), 2)),
        (
            "a struct",
            Dtype::Struct(vec![dageist_engine_contract::Field::new("x", Dtype::Int64)]),
        ),
    ];
    let opaque = ["Binary", "Categorical", "Enum"].map(|name| {
        (
            name,
            Dtype::Unclassified {
                name: name.to_owned(),
                display: name.to_owned(),
            },
        )
    });
    let rule = |source: Dtype, fill: Value| {
        rule_of(&walked_over(
            &one("LazyFrame.shift", json!({ "fill_value": fill })),
            &schema([("c", source)]),
        ))
        .map(|found| found.0)
    };
    let refused = Some("shift-fill-meets-the-shifted-dtype".to_owned());
    // A number typed without a dtype is no dtype of its own, and is the rule's for every one of them.
    for (label, source) in nested
        .iter()
        .map(|(label, source)| (*label, source))
        .chain(opaque.iter().map(|(label, source)| (*label, source)))
    {
        for fill in [
            literal(json!({ "integer": 1 }), None),
            literal(json!({ "float": 1.5 }), None),
        ] {
            assert_eq!(
                rule(source.clone(), fill.clone()),
                refused,
                "{label} filled with {fill}"
            );
        }
    }
    // A fill of a dtype of its own is the rule's where the shifted dtype has no class, and the tables'
    // where it has one.
    for (label, source) in &opaque {
        for fill in [
            literal(json!({ "flag": true }), None),
            literal(json!({ "integer": 1 }), Some("Int64")),
            literal(json!({ "flag": true }), Some("Boolean")),
        ] {
            assert_eq!(
                rule(source.clone(), fill.clone()),
                refused,
                "{label} filled with {fill}"
            );
        }
    }
    for (label, source) in &nested {
        let walk = walked_over(
            &one(
                "LazyFrame.shift",
                json!({ "fill_value": literal(json!({ "integer": 1 }), Some("Int64")) }),
            ),
            &schema([("c", source.clone())]),
        );
        assert!(walk.refusal().is_some(), "{label} filled with an Int64");
    }
    // A text is a fill a binary, a categorical and an enum take, and a number is one a number takes.
    assert_eq!(
        rule(opaque[0].1.clone(), literal(json!({ "string": "x" }), None)),
        None
    );
    assert_eq!(
        rule(Dtype::Int64, literal(json!({ "integer": 1 }), None)),
        None
    );
}

#[test]
fn a_unique_is_refused_a_list_of_no_key_and_nothing_else() {
    let keyed = |keys: Value| {
        walked(&one(
            "LazyFrame.unique",
            json!({ "subset": { "many": keys } }),
        ))
    };
    let walk = keyed(json!([]));
    let refusal = walk.refusal().expect("a list of no key is refused");
    assert_eq!(refusal.place().to_string(), "step \"s\", subset");
    assert!(matches!(
        refusal.refusal().source(),
        RefusalSource::Rule(rule) if rule.name() == "unique-keys-are-not-empty"
    ));
    assert!(keyed(json!([field("a")])).refusal().is_none());
    assert!(keyed(json!([field("a"), field("s")])).refusal().is_none());
    // Every column, and every word of `keep` and the order, need no list.
    for given in [
        json!({}),
        json!({ "keep": { "choice": "last" } }),
        json!({ "keep": { "choice": "none" }, "maintain_order": { "flag": true } }),
    ] {
        assert!(walked(&one("LazyFrame.unique", given)).refusal().is_none());
    }
}

#[test]
fn a_unique_is_refused_a_key_that_is_a_number_or_a_flag_written_alone() {
    let keyed = |key: Value| {
        walked(&one(
            "LazyFrame.unique",
            json!({ "subset": { "many": [key] } }),
        ))
    };
    for (value, kind) in [
        (json!({ "integer": 1 }), "int"),
        (json!({ "float": 1.5 }), "float"),
        (json!({ "flag": true }), "bool"),
    ] {
        let walk = keyed(literal(value.clone(), None));
        let refusal = walk.refusal().expect("a bare key is refused");
        assert_eq!(refusal.place().to_string(), "step \"s\", subset");
        assert!(matches!(
            refusal.refusal().source(),
            RefusalSource::Rule(rule) if rule.name() == "unique-key-is-not-a-bare-value"
        ));
        assert!(
            refusal
                .refusal()
                .to_string()
                .contains(&format!("cannot turn '{kind}' into selector"))
        );
    }
    // A literal given a dtype is an expression, and a column is one.
    assert!(
        keyed(literal(json!({ "integer": 1 }), Some("Int64")))
            .refusal()
            .is_none()
    );
    assert!(
        keyed(literal(json!({ "flag": true }), Some("Boolean")))
            .refusal()
            .is_none()
    );
    assert!(keyed(field("a")).refusal().is_none());
}

#[test]
fn a_clear_holds_a_count_and_no_expression() {
    assert!(
        walked(&one("LazyFrame.clear", json!({})))
            .refusal()
            .is_none()
    );
    assert!(
        walked(&one("LazyFrame.clear", json!({ "n": { "integer": 3 } })))
            .refusal()
            .is_none()
    );
}
