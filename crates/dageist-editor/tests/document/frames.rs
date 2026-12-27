//! What the walk decides about the column dtypes a frame operation examines.

use dageist_catalog::allowed::{reason_parts, rule_statement};
use dageist_editor::document::Document;
use dageist_engine_contract::{
    Dtype, Field, Inputs, RefusalSource, Stage, TimeUnit, TimeZonePolicy,
};
use serde_json::{Value, json};

use crate::support::{
    RequestContext, call, column_argument, document, engine_context, expression_from,
    fixture_engine, schema, step,
};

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
    // `is_nan` of a string is refused at execution, which the tables say of it as Python Polars
    // does of the step: `is_nan operation not supported for dtype str`.
    let walk = looking_at(&["a", "s"]);
    let refusal = walk.refusal().expect("a string column is refused");
    assert_eq!(refusal.location().to_string(), "step \"s\", subset");
    assert_eq!(
        refusal.refusal().source(),
        RefusalSource::Polars(Stage::Execution)
    );
    assert_eq!(
        refusal.refusal().reason(),
        "`is_nan` operation not supported for dtype `str`"
    );
    // An integer and a float hold no NaN, or may, and are accepted, as is a table of no name.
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
    expression_from(call("polars.lit", json!({ "value": literal })), vec![])
}

fn quantile(share: Value) -> String {
    one("LazyFrame.quantile", json!({ "quantile": share }))
}

/// Polars reads the share of `quantile` once for each column it computes a quantile of, and for
/// none where every column is a Boolean, a string, a null or nested.
#[test]
fn the_walk_reads_the_share_of_a_frames_quantile_for_the_columns_polars_computes() {
    let half = share(json!({ "float": 0.5 }));
    assert!(walked(&quantile(half.clone())).refusal().is_none());
    // A string is no share, for the integer and the float that Polars computes a quantile of.
    let walk = walked(&quantile(share(json!({ "string": "x" }))));
    let refusal = walk.refusal().expect("a string share is refused");
    assert_eq!(refusal.location().to_string(), "step \"s\", quantile");
    assert_eq!(
        refusal.refusal().source(),
        RefusalSource::Polars(Stage::SchemaResolution)
    );
    assert!(
        refusal.refusal().reason().contains("numeric"),
        "{}",
        refusal.refusal().reason()
    );
    assert!(
        walked(&quantile(share(json!({ "boolean": true }))))
            .refusal()
            .is_some()
    );
    // The column itself is the rows, where a scalar is wanted.
    assert!(walked(&quantile(column_argument("a"))).refusal().is_some());
    // Where no column is one Polars computes a quantile of, the share is read for none.
    let strings = schema([("s", Dtype::String), ("b", Dtype::Boolean)]);
    for text in [
        quantile(share(json!({ "string": "x" }))),
        quantile(share(json!({ "float": 7.5 }))),
        quantile(column_argument("s")),
    ] {
        assert!(walked_over(&text, &strings).refusal().is_none(), "{text}");
    }
    // The interpolation is one of the six words, and the step takes no other option.
    let linear = one(
        "LazyFrame.quantile",
        json!({ "quantile": half, "interpolation": { "choice": "linear" } }),
    );
    assert!(walked(&linear).refusal().is_none());
}

fn integer_literal(value: i64) -> Value {
    share(json!({ "integer": value }))
}

/// Python runs the method of an expression of `shift` over every column, so the walk asks the
/// tables of `Expr.shift` for each column with the count and the fill the step is given, and
/// refuses where the method does, at the argument of the step.
#[test]
fn the_walk_judges_the_count_and_the_fill_of_a_shift_for_each_column() {
    let shifted = |given: Value| walked(&one("LazyFrame.shift", given));
    assert!(shifted(json!({})).refusal().is_none());
    assert!(
        shifted(json!({ "n": integer_literal(2) }))
            .refusal()
            .is_none()
    );
    // The fill is a scalar, which a column is not.
    let walk = shifted(json!({ "fill_value": column_argument("a") }));
    let refusal = walk.refusal().expect("a column fill is refused");
    assert_eq!(refusal.location().to_string(), "step \"s\"");
    assert!(matches!(refusal.refusal().source(), RefusalSource::Rule(_)));
    // The count is a scalar too.
    assert!(
        shifted(json!({ "n": column_argument("a") }))
            .refusal()
            .is_some()
    );
}

/// A literal of `value`, given the dtype `word` where it is one.
fn literal(value: Value, word: Option<&str>) -> Value {
    let mut arguments = json!({ "value": value });
    if let Some(word) = word {
        arguments["dtype"] = json!({ "dtype": word });
    }
    expression_from(call("polars.lit", arguments), vec![])
}

/// Whether the walk of `LazyFrame.fill_null` of `value`, with `matches_supertype` as given, asks
/// the tables of `Expr.fill_null` of the column of `dtype`, which a refusal at the step shows where
/// the tables refuse the value beside the dtype. For example, a date has no supertype with a
/// Boolean. A list also takes no numeric fill.
fn fills(value: Value, supertype: Option<bool>, dtype: Dtype) -> bool {
    let mut given = json!({ "value": value });
    if let Some(supertype) = supertype {
        given["matches_supertype"] = json!({ "boolean": supertype });
    }
    let refusal = walked_over(&one("LazyFrame.fill_null", given), &schema([("c", dtype)]))
        .refusal()
        .map(|found| found.location().to_string());
    match refusal.as_deref() {
        None => false,
        Some("step \"s\"") => true,
        other => panic!("refused somewhere else: {other:?}"),
    }
}

/// Python fills the columns of the dtypes that the Python type of a numeric or Boolean literal
/// written alone lists, and every column where the value is an expression or a strategy is given:
/// so a numeric literal written alone is asked of no list and a Boolean of no date, and the same
/// value given a dtype, which Python reads as an expression, is asked of the column and refused
/// beside it.
#[test]
fn the_walk_asks_a_fill_of_the_columns_python_fills() {
    let list = || Dtype::List(Box::new(Dtype::Int64));
    for supertype in [None, Some(true), Some(false)] {
        for (value, dtype, column) in [
            (json!({ "integer": 0 }), "Int64", list()),
            (json!({ "float": 0.5 }), "Float64", list()),
            (json!({ "boolean": true }), "Boolean", Dtype::Date),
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
    // Which numeric columns a bare numeric literal fills is the pick the catalogue tests, and the
    // grids of the dtypes hold to Polars; a table of numeric columns and a `Null` column takes the
    // literal written alone or given a dtype.
    let filled = schema([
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
            &filled,
        );
        assert!(walk.refusal().is_none());
    }
    // A strategy fills every column, and a column that Polars cannot fill by it is refused at the
    // step.
    let by = |word: &str, source: &dageist_engine_contract::Schema| {
        walked_over(
            &one(
                "LazyFrame.fill_null",
                json!({ "strategy": { "choice": word } }),
            ),
            source,
        )
    };
    assert!(by("forward", &filled).refusal().is_none());
    let refusal = by("mean", &schema([("s", Dtype::String)]))
        .refusal()
        .map(|found| found.location().to_string());
    assert_eq!(refusal.as_deref(), Some("step \"s\""));
    // Dates have a mean, as a column of dates is filled by it.
    let dates = schema([("a", Dtype::Date), ("b", Dtype::Date)]);
    assert!(by("mean", &dates).refusal().is_none());
}

/// The rule a refusal of the step comes from, and the `Location` it is at.
fn rule_of(walk: &dageist_editor::document::Walk) -> Option<(String, String)> {
    walk.refusal().map(|found| {
        let name = match found.refusal().source() {
            RefusalSource::Rule(rule) => rule.name().to_owned(),
            other => format!("{other:?}"),
        };
        (name, found.location().to_string())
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
            json!({ "exprs": { "list": [expression_from(call("polars.col", json!({ "name": columns(&["a"]) })), vec![method])] } }),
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
fn a_shift_of_a_nested_or_unclassified_column_refuses_a_numeric_fill() {
    let nested = [
        ("a list", Dtype::List(Box::new(Dtype::Int64))),
        ("an array", Dtype::Array(Box::new(Dtype::Int64), 2)),
        (
            "a struct",
            Dtype::Struct(vec![dageist_engine_contract::Field::new("x", Dtype::Int64)]),
        ),
    ];
    let [categorical, enumeration] = ["Categorical", "Enum"].map(|name| {
        (
            name,
            Dtype::Unclassified {
                name: name.to_owned(),
                display: name.to_owned(),
            },
        )
    });
    // The dtypes that have a dtype in common with strings, nulls and their own alone.
    let opaque = [("Binary", Dtype::Binary), categorical, enumeration];
    let rule = |source: Dtype, fill: Value| {
        rule_of(&walked_over(
            &one("LazyFrame.shift", json!({ "fill_value": fill })),
            &schema([("c", source)]),
        ))
        .map(|found| found.0)
    };
    let refused = Some("shift-fill-meets-the-shifted-dtype".to_owned());
    // A numeric literal without an explicit dtype is no dtype of its own, and is the rule's for
    // every one of them.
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
    // A fill of a dtype of its own is the rule's where the shifted dtype is one of these, and the
    // tables' where it is another.
    for (label, source) in &opaque {
        for fill in [
            literal(json!({ "boolean": true }), None),
            literal(json!({ "integer": 1 }), Some("Int64")),
            literal(json!({ "boolean": true }), Some("Boolean")),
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
    // A string is a fill a binary, a categorical and an enum take, and a numeric literal is one a
    // numeric column takes.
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
            json!({ "subset": { "list": keys } }),
        ))
    };
    let walk = keyed(json!([]));
    let refusal = walk.refusal().expect("a list of no key is refused");
    assert_eq!(refusal.location().to_string(), "step \"s\", subset");
    assert!(matches!(
        refusal.refusal().source(),
        RefusalSource::Rule(rule) if rule.name() == "unique-keys-are-not-empty"
    ));
    assert!(keyed(json!([column_argument("a")])).refusal().is_none());
    assert!(
        keyed(json!([column_argument("a"), column_argument("s")]))
            .refusal()
            .is_none()
    );
    // Every column, and every word of `keep` and the order, need no list.
    for given in [
        json!({}),
        json!({ "keep": { "choice": "last" } }),
        json!({ "keep": { "choice": "none" }, "maintain_order": { "boolean": true } }),
    ] {
        assert!(walked(&one("LazyFrame.unique", given)).refusal().is_none());
    }
}

#[test]
fn a_unique_is_refused_a_key_that_is_a_numeric_or_boolean_literal_written_alone() {
    let keyed = |key: Value| {
        walked(&one(
            "LazyFrame.unique",
            json!({ "subset": { "list": [key] } }),
        ))
    };
    for (value, kind) in [
        (json!({ "integer": 1 }), "int"),
        (json!({ "float": 1.5 }), "float"),
        (json!({ "boolean": true }), "bool"),
    ] {
        let walk = keyed(literal(value.clone(), None));
        let refusal = walk.refusal().expect("a bare key is refused");
        assert_eq!(refusal.location().to_string(), "step \"s\", subset");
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
        keyed(literal(json!({ "boolean": true }), Some("Boolean")))
            .refusal()
            .is_none()
    );
    assert!(keyed(column_argument("a")).refusal().is_none());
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

/// The rule a refusal comes from and the `Location` it is at, as `rule_of` reads them, for a step
/// of the table of `source`.
fn rule_over(text: &str, source: &dageist_engine_contract::Schema) -> Option<(String, String)> {
    rule_of(&walked_over(text, source))
}

fn pairs_of(entries: &[(&str, &str)]) -> Value {
    json!({ "pairs": entries
        .iter()
        .map(|(name, dtype)| json!([{ "columns": [name] }, { "dtype": dtype }]))
        .collect::<Vec<_>>() })
}

/// A cast is judged for each pair by what the tables say of `Expr.cast` of that column to that
/// dtype, at the pair that is refused.
#[test]
fn a_cast_is_judged_for_each_pair_by_the_cast_of_its_column() {
    let table = schema([
        ("a", Dtype::Int64),
        ("d", Dtype::Date),
        ("s", Dtype::String),
    ]);
    let cast =
        |dtypes: Value| walked_over(&one("LazyFrame.cast", json!({ "dtypes": dtypes })), &table);
    // An integer and a string cast to a float and a date to a string, as the method of an
    // expression does.
    let fine = cast(pairs_of(&[("a", "Float64"), ("d", "String")]));
    assert!(
        fine.refusal().is_none(),
        "{:?}",
        fine.refusal().map(|found| found.refusal().to_string())
    );
    // A date cast to a Boolean is refused, at the pair that holds it, whatever the pair before it.
    let walk = cast(pairs_of(&[("a", "Float64"), ("d", "Boolean")]));
    let refusal = walk.refusal().expect("a date is not cast to a Boolean");
    assert_eq!(
        refusal.location().to_string(),
        "step \"s\", dtypes entry 2 value"
    );
    assert_eq!(refusal.column(), Some("d"));
    assert_eq!(
        refusal.refusal().source(),
        RefusalSource::Polars(Stage::Execution)
    );
    assert!(
        refusal
            .refusal()
            .reason()
            .contains("casting from Date to Boolean"),
        "{}",
        refusal.refusal().reason()
    );
    // A list is a target a document writes: a list is cast to a list of another element, and a
    // integer is refused one, as Python Polars 2.2.0 does (`casting from Int64 to list
    // type is not supported`).
    let lists = schema([
        ("a", Dtype::Int64),
        ("l", Dtype::List(Box::new(Dtype::Int64))),
    ]);
    let cast_lists = |word: &str, name: &str| {
        walked_over(
            &one(
                "LazyFrame.cast",
                json!({ "dtypes": pairs_of(&[(name, word)]) }),
            ),
            &lists,
        )
    };
    for word in ["List(Int64)", "List(String)"] {
        assert!(cast_lists(word, "l").refusal().is_none(), "{word}");
        let walk = cast_lists(word, "a");
        let refusal = walk.refusal().expect("an integer is not cast to a list");
        assert!(
            refusal.refusal().reason().contains("to list type"),
            "{}",
            refusal.refusal().reason()
        );
    }
    // A column the table does not have is no pair the walk judges, as it checks no name of a step.
    assert!(cast(pairs_of(&[("nope", "Boolean")])).refusal().is_none());
    // An empty list of pairs casts no column and is not refused.
    assert!(cast(json!({ "pairs": [] })).refusal().is_none());
}

/// One dtype casts every column, so a column that cannot be cast to it refuses the step, and the
/// refusal is at the dtype.
#[test]
fn a_cast_of_one_dtype_is_judged_for_every_column() {
    let table = schema([("a", Dtype::Int64), ("d", Dtype::Date)]);
    let cast = |word: &str, strict: Option<bool>| {
        let mut given = json!({ "dtypes": { "dtype": word } });
        if let Some(strict) = strict {
            given["strict"] = json!({ "boolean": strict });
        }
        walked_over(&one("LazyFrame.cast", given), &table)
    };
    assert!(cast("String", None).refusal().is_none());
    let walk = cast("Boolean", None);
    let refusal = walk.refusal().expect("a date is not cast to a Boolean");
    assert_eq!(refusal.location().to_string(), "step \"s\", dtypes");
    // How strict the cast is does not change what the tables say of a conversion that is
    // never supported.
    assert!(cast("Boolean", Some(false)).refusal().is_some());
}

/// A string column cast to `Float64` is refused for the conversion in Polars' words, in either form
/// of `dtypes`, with nothing of the frame the tables were measured on: no column `a`, no count of
/// values and no sample values.
#[test]
fn a_string_column_cast_to_float64_is_refused_without_the_frame_the_tables_were_measured_on() {
    let table = schema([("product_id", Dtype::Int64), ("product", Dtype::String)]);
    let cast =
        |dtypes: Value| walked_over(&one("LazyFrame.cast", json!({ "dtypes": dtypes })), &table);
    for (dtypes, location) in [
        (
            pairs_of(&[("product_id", "Float64"), ("product", "Float64")]),
            "step \"s\", dtypes entry 2 value",
        ),
        (json!({ "dtype": "Float64" }), "step \"s\", dtypes"),
    ] {
        let walk = cast(dtypes);
        let refusal = walk.refusal().expect("a string is not cast to a float");
        assert_eq!(refusal.location().to_string(), location);
        assert_eq!(
            refusal.refusal().source(),
            RefusalSource::Polars(Stage::Execution)
        );
        assert_eq!(
            refusal.refusal().reason(),
            "conversion from `str` to `f64` failed"
        );
        // The location holds no name of the column in the form of one dtype, and several in a pair.
        assert_eq!(refusal.column(), Some("product"));
    }
}

/// A pair that names two columns is refused at the one of them that cannot be cast, and a `List`
/// column is refused its cast in Polars' words of it, with nothing of the frame the tables were
/// measured on.
#[test]
fn a_cast_that_names_two_columns_is_refused_for_the_second_and_a_list_in_polars_words() {
    let table = schema([
        ("product_id", Dtype::Int64),
        ("product", Dtype::String),
        ("tags", Dtype::List(Box::new(Dtype::Int64))),
    ]);
    let cast =
        |dtypes: Value| walked_over(&one("LazyFrame.cast", json!({ "dtypes": dtypes })), &table);
    let both =
        json!({ "pairs": [[{ "columns": ["product_id", "product"] }, { "dtype": "Float64" }]] });
    let walk = cast(both);
    let refusal = walk.refusal().expect("a string is not cast to a float");
    assert_eq!(
        refusal.location().to_string(),
        "step \"s\", dtypes entry 1 value"
    );
    assert_eq!(refusal.column(), Some("product"));
    assert_eq!(
        refusal.refusal().reason(),
        "conversion from `str` to `f64` failed"
    );
    let walk = cast(pairs_of(&[("tags", "String")]));
    let refusal = walk.refusal().expect("a list is not cast to a string");
    assert_eq!(refusal.column(), Some("tags"));
    assert_eq!(
        refusal.refusal().source(),
        RefusalSource::Polars(Stage::Execution)
    );
    assert_eq!(
        refusal.refusal().reason(),
        "cannot cast List type (inner: 'Int64', to: 'String')"
    );
}

/// A column that is no list or array is refused by the rule, at the parameter that names it.
#[test]
fn an_explode_is_refused_a_column_that_is_no_list_or_array() {
    let table = schema([
        ("k", Dtype::Int64),
        ("l", Dtype::List(Box::new(Dtype::Int64))),
        ("a", Dtype::Array(Box::new(Dtype::String), 2)),
        ("t", Dtype::Struct(Vec::new())),
    ]);
    let explode = |given: Value| rule_over(&one("LazyFrame.explode", given), &table);
    assert_eq!(explode(json!({ "columns": columns(&["l"]) })), None);
    assert_eq!(explode(json!({ "columns": columns(&["l", "a"]) })), None);
    assert_eq!(
        explode(json!({ "columns": columns(&["k"]) })),
        Some((
            "explode-takes-lists-and-arrays".to_owned(),
            "step \"s\", columns".to_owned()
        ))
    );
    // The columns that follow are held to it as the first is, at their own parameter.
    assert_eq!(
        explode(
            json!({ "columns": { "columns": ["l"] }, "more_columns": { "list": [{ "columns": ["t"] }] } })
        ),
        Some((
            "explode-takes-lists-and-arrays".to_owned(),
            "step \"s\", more_columns".to_owned()
        ))
    );
    // A column the table does not have is judged by Polars, which the walk leaves to the rows.
    assert_eq!(explode(json!({ "columns": columns(&["nope"]) })), None);
}

/// A column of an unnest is a struct, and what it makes meets no column.
#[test]
fn an_unnest_is_refused_a_column_that_is_no_struct_and_a_name_it_makes_twice() {
    let fields = |names: &[&str]| {
        Dtype::Struct(
            names
                .iter()
                .map(|name| dageist_engine_contract::Field::new((*name).to_owned(), Dtype::Int64))
                .collect(),
        )
    };
    let table = schema([
        ("k", Dtype::Int64),
        ("s", fields(&["x", "y"])),
        ("t", fields(&["y"])),
        ("x", Dtype::Int64),
    ]);
    let unnest = |given: Value| rule_over(&one("LazyFrame.unnest", given), &table);
    assert_eq!(
        unnest(json!({ "columns": columns(&["k"]) })),
        Some((
            "unnest-takes-structs".to_owned(),
            "step \"s\", columns".to_owned()
        ))
    );
    // A field named as a column the step keeps, and one named as the field of another struct.
    assert_eq!(
        unnest(json!({ "columns": columns(&["s"]) })).map(|found| found.0),
        Some("unnest-fields-meet-no-column".to_owned())
    );
    assert_eq!(
        unnest(json!({ "columns": { "columns": ["t"] }, "more_columns": { "list": [{ "columns": ["s"] }] } }))
            .map(|found| found.0),
        Some("unnest-fields-meet-no-column".to_owned())
    );
    // The separator tells the fields of a struct apart from the columns it meets.
    assert_eq!(
        unnest(json!({ "columns": { "columns": ["s"] }, "separator": { "string": "_" } })),
        None
    );
    // Where none is named, every struct is, and the columns of the others are kept.
    assert_eq!(
        unnest(json!({})).map(|found| found.0),
        Some("unnest-fields-meet-no-column".to_owned())
    );
    assert_eq!(unnest(json!({ "separator": { "string": "_" } })), None);
    // A column that is unnested does not keep its own name, so its own field of that name is fine.
    let same = schema([("s", fields(&["s"])), ("u", Dtype::Int64)]);
    assert_eq!(
        rule_over(
            &one("LazyFrame.unnest", json!({ "columns": columns(&["s"]) })),
            &same
        ),
        None
    );
}

/// The names an unpivot gives are two names, and no column of the table, whether the step reads it
/// as `on`, as `index` or leaves it out.
#[test]
fn an_unpivot_is_refused_a_name_that_is_a_column_or_the_name_of_the_other() {
    let table = schema([
        ("k", Dtype::Int64),
        ("a", Dtype::Int64),
        ("value", Dtype::Int64),
    ]);
    let unpivot = |given: Value| rule_over(&one("LazyFrame.unpivot", given), &table);
    // The default name `value` is the name of a column.
    assert_eq!(
        unpivot(json!({ "on": { "columns": ["a"] } })),
        Some((
            "unpivot-names-meet-no-column".to_owned(),
            "step \"s\"".to_owned()
        ))
    );
    assert_eq!(
        unpivot(json!({ "on": { "columns": ["a"] }, "value_name": { "string": "what" } })),
        None
    );
    assert_eq!(
        unpivot(json!({ "variable_name": { "string": "k" }, "value_name": { "string": "what" } })),
        Some((
            "unpivot-names-meet-no-column".to_owned(),
            "step \"s\", variable_name".to_owned()
        ))
    );
    assert_eq!(
        unpivot(json!({ "variable_name": { "string": "v" }, "value_name": { "string": "v" } })),
        Some((
            "unpivot-names-meet-no-column".to_owned(),
            "step \"s\", value_name".to_owned()
        ))
    );
}

/// The values of an unpivot are what the tables say of the columns it turns into rows, cast to
/// their supertype as the values of a `coalesce` are.
#[test]
fn an_unpivot_is_judged_by_what_its_columns_are_together() {
    let table = schema([
        ("k", Dtype::Int64),
        ("a", Dtype::Int64),
        ("b", Dtype::Float64),
        ("d", Dtype::Date),
        (
            "r",
            Dtype::Duration(dageist_engine_contract::TimeUnit::Microseconds),
        ),
    ]);
    let unpivot = |on: &[&str]| {
        walked_over(
            &one(
                "LazyFrame.unpivot",
                json!({ "on": { "columns": on }, "index": { "columns": ["k"] } }),
            ),
            &table,
        )
    };
    assert!(unpivot(&["a", "b"]).refusal().is_none());
    assert!(unpivot(&["a"]).refusal().is_none());
    let walk = unpivot(&["d", "r"]);
    let refusal = walk
        .refusal()
        .expect("a date and a duration are no one dtype");
    assert_eq!(refusal.location().to_string(), "step \"s\", on");
}

/// Where the tables give the supertype of two unequal columns, an unpivot of them is known, with or
/// without a column after them: the walk marks the step not known only where the tables cannot say
/// their supertype. The expectations are what Python Polars 2.2.0 resolves for the same dtypes at
/// schema resolution (`unpivot` of columns of no rows): the dtype of the values of each is exact, a
/// float, the `Datetime` that is the supertype of a date and a `Datetime`, the decimal of the wider
/// precision and scale, and an integer of 128 bits.
#[test]
fn an_unpivot_of_unequal_columns_with_a_known_supertype_is_known_in_every_context() {
    let table = schema([
        ("k", Dtype::Int64),
        ("i", Dtype::Int64),
        ("u", Dtype::UInt64),
        ("f", Dtype::Float64),
        ("d", Dtype::Date),
        ("t", Dtype::Datetime(TimeUnit::Milliseconds, None)),
        ("m1", Dtype::Decimal(5, 1)),
        ("m2", Dtype::Decimal(10, 3)),
    ]);
    let unpivoted = |on: &[&str]| {
        walked_over(
            &one(
                "LazyFrame.unpivot",
                json!({ "on": { "columns": on }, "index": { "columns": ["k"] } }),
            ),
            &table,
        )
    };
    for on in [
        vec!["i", "f"],
        vec!["f", "i"],
        vec!["i", "f", "i"],
        vec!["i", "f", "f", "u"],
        vec!["d", "t"],
        vec!["t", "d"],
        vec!["d", "t", "d"],
        vec!["m1", "m2"],
        vec!["m2", "m1"],
        vec!["m1", "m2", "m1"],
        vec!["i", "u"],
        vec!["u", "i"],
        vec!["i", "u", "i"],
    ] {
        let walk = unpivoted(&on);
        assert_eq!(walk.refusal(), None, "{on:?}");
        assert_eq!(walk.not_known(), None, "{on:?}");
    }
}

/// An explode takes at least one column: a list of none, and none in `more_columns` either, is
/// refused by its rule, while a column in `more_columns` makes up for a list of none, since Python
/// takes the union of the selectors of both. A name written twice is one column.
#[test]
fn an_explode_is_refused_no_column_and_reads_a_name_written_twice_as_one() {
    let table = schema([
        ("k", Dtype::Int64),
        ("l", Dtype::List(Box::new(Dtype::Int64))),
    ]);
    let explode = |given: Value| rule_over(&one("LazyFrame.explode", given), &table);
    assert_eq!(
        explode(json!({ "columns": columns(&[]) })),
        Some((
            "explode-takes-a-column".to_owned(),
            "step \"s\", columns".to_owned()
        ))
    );
    assert_eq!(
        explode(
            json!({ "columns": columns(&[]), "more_columns": { "list": [{ "columns": [] }] } })
        )
        .map(|found| found.0),
        Some("explode-takes-a-column".to_owned())
    );
    assert_eq!(
        explode(
            json!({ "columns": columns(&[]), "more_columns": { "list": [{ "columns": ["l"] }] } })
        ),
        None
    );
    assert_eq!(explode(json!({ "columns": columns(&["l", "l"]) })), None);
    // The second position a column is named at is the one that is not refused when the first is.
    assert_eq!(
        explode(json!({ "columns": columns(&["k", "k"]) })),
        Some((
            "explode-takes-lists-and-arrays".to_owned(),
            "step \"s\", columns".to_owned()
        ))
    );
    // A name written as a pattern picks columns the walk does not read.
    assert_eq!(explode(json!({ "columns": columns(&["^l$"]) })), None);
    assert_eq!(explode(json!({ "columns": columns(&["^k$"]) })), None);
}

/// An unnest reads a struct written twice as one, a list of none as unnesting none, and a pattern
/// as picking columns the walk does not read.
#[test]
fn an_unnest_reads_a_name_written_twice_as_one_and_a_list_of_none_as_none() {
    let fields = |names: &[&str]| {
        Dtype::Struct(
            names
                .iter()
                .map(|name| dageist_engine_contract::Field::new((*name).to_owned(), Dtype::Int64))
                .collect(),
        )
    };
    let table = schema([
        ("s", fields(&["x"])),
        ("t", fields(&["x"])),
        ("n", Dtype::Int64),
    ]);
    let unnest = |given: Value| rule_over(&one("LazyFrame.unnest", given), &table);
    assert_eq!(unnest(json!({ "columns": columns(&["s", "s"]) })), None);
    assert_eq!(
        unnest(
            json!({ "columns": columns(&["s"]), "more_columns": { "list": [{ "columns": ["s"] }] } })
        ),
        None
    );
    // A list of none unnests none, where none given unnests every struct, whose fields meet.
    assert_eq!(unnest(json!({ "columns": columns(&[]) })), None);
    assert_eq!(
        unnest(json!({})).map(|found| found.0),
        Some("unnest-fields-meet-no-column".to_owned())
    );
    // Two structs whose fields meet are refused wherever each is written.
    assert_eq!(
        unnest(json!({ "columns": columns(&["s"]), "more_columns": { "list": [{ "columns": ["t"] }] } }))
            .map(|found| found.0),
        Some("unnest-fields-meet-no-column".to_owned())
    );
    assert_eq!(
        unnest(
            json!({ "columns": columns(&[]), "more_columns": { "list": [{ "columns": ["t"] }] } })
        ),
        None
    );
    // A pattern picks columns the walk does not read, so the names they make are left to Polars.
    assert_eq!(unnest(json!({ "columns": columns(&["^s$", "t"]) })), None);
}

/// The values of an unpivot are cast to the supertype Polars finds one pair after another, starting
/// from the dtype Null, and fails to find one for a binary, a categorical and an enum beside a
/// dtype of another dtype, which it panics on instead of refusing.
#[test]
fn an_unpivot_of_a_binary_a_categorical_or_an_enum_is_refused_where_polars_finds_no_supertype() {
    let opaque = |name: &str, display: &str| Dtype::Unclassified {
        name: name.to_owned(),
        display: display.to_owned(),
    };
    let table = schema([
        ("k", Dtype::Int64),
        ("a", Dtype::Int64),
        ("b", Dtype::Binary),
        ("c", opaque("Categorical", "cat")),
        ("e", opaque("Enum", "enum")),
        ("s", Dtype::String),
        ("n", Dtype::Null),
        ("d", Dtype::Date),
        ("b2", Dtype::Binary),
        (
            "ll",
            Dtype::List(Box::new(Dtype::List(Box::new(Dtype::Int64)))),
        ),
    ]);
    let unpivot = |on: &[&str]| {
        walked_over(
            &one(
                "LazyFrame.unpivot",
                json!({ "on": { "columns": on }, "index": { "columns": ["k"] } }),
            ),
            &table,
        )
    };
    let rule = |on: &[&str]| rule_of(&unpivot(on)).map(|found| found.0);
    let refused = Some("unpivot-values-share-a-dtype".to_owned());
    // A binary beside an integer, a date, a categorical or an enum.
    for on in [
        ["b", "a"],
        ["a", "b"],
        ["b", "d"],
        ["b", "c"],
        ["b", "ll"],
        ["ll", "b"],
        ["c", "e"],
        ["c", "a"],
        ["e", "a"],
    ] {
        assert_eq!(rule(&on), refused, "{on:?}");
    }
    // The same dtype twice, the dtype Null beside any, and one column alone.
    for on in [["b", "b2"], ["n", "b"], ["b", "n"], ["c", "c"], ["e", "n"]] {
        assert_eq!(rule(&on), None, "{on:?}");
    }
    assert_eq!(rule(&["b"]), None);
    // The supertype of a string and a categorical or an enum is a string, and of a string and a
    // binary a binary, which has none with a numeric dtype after them, whichever of the two comes
    // first.
    assert_eq!(rule(&["c", "s"]), None);
    assert_eq!(rule(&["e", "s"]), None);
    assert_eq!(rule(&["b", "s"]), None);
    assert_eq!(rule(&["c", "s", "a"]), None);
    assert_eq!(rule(&["s", "e", "a"]), None);
    assert_eq!(rule(&["b", "s", "a"]), refused);
    assert_eq!(rule(&["s", "b", "a"]), refused);
    // Where `on` is left out, the columns that are no index are the values.
    let walk = walked_over(
        &one(
            "LazyFrame.unpivot",
            json!({ "index": { "columns": ["k"] } }),
        ),
        &table,
    );
    assert_eq!(
        rule_of(&walk).map(|found| found.0),
        Some("unpivot-values-share-a-dtype".to_owned())
    );
    // A pattern picks columns the walk does not read.
    let walk = walked_over(
        &one(
            "LazyFrame.unpivot",
            json!({ "on": { "columns": ["^b$", "a"] } }),
        ),
        &table,
    );
    assert!(walk.refusal().is_none());
}

/// Polars finds the dtype of the values of an unpivot by taking each column's dtype, in the order
/// the step names them, with what it found for the columns before it, whatever their number: three
/// columns of which every two have a supertype may have none for all three, and the order decides
/// some, which the walk follows by folding the pairs through the supertype the tables give of two
/// columns. The expectations are what Python Polars 2.2.0 resolves for the same dtypes at schema
/// resolution (`unpivot` of columns of no rows).
#[test]
fn an_unpivot_of_any_number_of_columns_is_refused_where_polars_folds_their_dtypes_to_none() {
    let opaque = |name: &str, display: &str| Dtype::Unclassified {
        name: name.to_owned(),
        display: display.to_owned(),
    };
    let list = || Dtype::List(Box::new(Dtype::Int64));
    let table = schema([
        ("k", Dtype::Int64),
        ("i", Dtype::Int64),
        ("i2", Dtype::Int64),
        ("u", Dtype::UInt64),
        ("f", Dtype::Float32),
        ("d", Dtype::Date),
        ("t", Dtype::Datetime(TimeUnit::Microseconds, None)),
        ("l", list()),
        ("s", Dtype::String),
        ("n", Dtype::Null),
        ("b", Dtype::Binary),
        ("c", opaque("Categorical", "cat")),
        (
            "z1",
            Dtype::Datetime(TimeUnit::Microseconds, Some("UTC".to_owned())),
        ),
        (
            "z2",
            Dtype::Datetime(TimeUnit::Microseconds, Some("Asia/Tokyo".to_owned())),
        ),
        ("a2", Dtype::Array(Box::new(Dtype::Int64), 2)),
    ]);
    let refuses = |on: &[&str]| {
        walked_over(
            &one(
                "LazyFrame.unpivot",
                json!({ "on": { "columns": on }, "index": { "columns": ["k"] } }),
            ),
            &table,
        )
        .refusal()
        .is_some()
    };
    // No supertype for three, though every two have one: the supertype of integers of each
    // signedness is an integer of 128 bits, which has none with a date or a `Datetime`.
    for on in [["i", "u", "d"], ["u", "i", "t"]] {
        assert!(refuses(&on), "{on:?}");
    }
    // The same three in the order that has one, and in another that gives another: the order
    // decides.
    for on in [["d", "u", "i"], ["i", "d", "u"]] {
        assert!(!refuses(&on), "{on:?}");
    }
    // A list in any position among three, and in the fourth position.
    for on in [["i", "i2", "l"], ["i", "l", "i2"], ["l", "i", "i2"]] {
        assert!(refuses(&on), "{on:?}");
    }
    // A string resolves as the dtype of the value but cannot take a list at execution.
    assert!(refuses(&["s", "s", "l"]));
    assert!(refuses(&["l", "l", "i"]));
    assert!(refuses(&["i", "i2", "i", "l"]));
    assert!(refuses(&["a2", "a2", "i"]));
    // Two zones beside each other, or with a date or the same zone between them, and a `Datetime`
    // with no zone beside one with.
    for on in [
        ["z1", "z1", "z2"],
        ["z1", "d", "z2"],
        ["d", "z1", "z2"],
        ["t", "z1", "z1"],
    ] {
        assert!(refuses(&on), "{on:?}");
    }
    // What has a dtype in common with the dtype the others found, as a string has with anything.
    for on in [
        ["f", "i", "u"],
        ["i", "i2", "i"],
        ["i", "s", "b"],
        ["c", "s", "b"],
        ["s", "c", "i"],
        ["n", "i", "u"],
    ] {
        assert!(!refuses(&on), "{on:?}");
    }
    // A binary, a categorical and an enum have a supertype with a string, the dtype Null and their
    // own dtype, whatever comes before them, and their supertype with a string is what the fold
    // holds for the rest.
    for on in [["i", "b", "s"], ["b", "s", "c"], ["n", "i", "b"]] {
        assert!(refuses(&on), "{on:?}");
    }
    assert!(refuses(&["i", "s", "b", "i2"]));
    assert!(!refuses(&["i", "s", "s", "b", "s"]));
}

/// The supertype of two arrays of other widths, or two structs of other fields, is not known to the
/// tables, so an unpivot of them is neither refused nor allowed as known: the walk says the step is
/// not known, with the words the coalesce of the same two gives, wherever they stand among the
/// columns, and a column after them is not judged against a dtype the walk does not have. Polars
/// 2.2.0 resolves the schema of the arrays and panics at schema resolution of the structs of fields
/// that have no dtype in common, with a date or an integer after either, and of an integer and a
/// decimal with a date after them.
#[test]
fn an_unpivot_of_arrays_of_other_widths_or_structs_of_other_fields_is_not_known() {
    let table = schema([
        ("k", Dtype::Int64),
        ("i", Dtype::Int64),
        ("d", Dtype::Date),
        ("m", Dtype::Decimal(5, 1)),
        ("a2", Dtype::Array(Box::new(Dtype::Int64), 2)),
        ("a3", Dtype::Array(Box::new(Dtype::Int64), 3)),
        ("s1", Dtype::Struct(vec![Field::new("x", Dtype::Int64)])),
        (
            "s2",
            Dtype::Struct(vec![Field::new("x", Dtype::List(Box::new(Dtype::Int64)))]),
        ),
    ]);
    let unpivoted = |on: &[&str]| {
        walked_over(
            &one(
                "LazyFrame.unpivot",
                json!({ "on": { "columns": on }, "index": { "columns": ["k"] } }),
            ),
            &table,
        )
    };
    for (on, said) in [
        (vec!["a2", "a3"], "width"),
        (vec!["a2", "a3", "d"], "width"),
        (vec!["a2", "a3", "i"], "width"),
        (vec!["s1", "s2"], "fields"),
        (vec!["s1", "s2", "i"], "fields"),
        // The supertype of an integer and a decimal is a decimal of a precision the tables do not
        // say: Polars gives 38 digits for an integer of 64 bits and the decimal's own for one of
        // 8, and resolves no dtype for it and a date after it.
        (vec!["i", "m"], "`unpivot` combines"),
        (vec!["i", "m", "d"], "`unpivot` combines"),
    ] {
        let walk = unpivoted(&on);
        assert_eq!(walk.refusal(), None, "{on:?}");
        assert!(
            walk.not_known().is_some_and(|reason| reason.contains(said)),
            "{on:?}: {:?}",
            walk.not_known()
        );
    }
    // The same width and the same fields are their own supertype, which the walk knows.
    for on in [vec!["a2", "a2", "a2"], vec!["s1", "s1", "s1"]] {
        let walk = unpivoted(&on);
        assert_eq!(walk.refusal(), None, "{on:?}");
        assert_eq!(walk.not_known(), None, "{on:?}");
    }
    // A struct beside a numeric column is refused whatever its fields: in Polars 2.2.0 the
    // supertype of a numeric dtype and a struct of one field is the struct, which the tables,
    // measured on a struct of two, do not say, so the walk is stricter there by design.
    for on in [vec!["i", "s1"], vec!["s1", "i"]] {
        assert!(unpivoted(&on).refusal().is_some(), "{on:?}");
    }
}

/// How strict a cast is changes what the tables say of it: the same pair is judged as the cast of
/// an expression that is strict where `strict` is not given or is true, and as one that is not
/// where it is false.
#[test]
fn a_cast_is_judged_as_strict_or_not_as_it_is_given() {
    let table = schema([("s", Dtype::String)]);
    let cast = |strict: Option<bool>| {
        let mut given = json!({ "dtypes": pairs_of(&[("s", "Int64")]) });
        if let Some(strict) = strict {
            given["strict"] = json!({ "boolean": strict });
        }
        walked_over(&one("LazyFrame.cast", given), &table)
    };
    assert!(cast(None).refusal().is_some());
    assert!(cast(Some(true)).refusal().is_some());
    assert!(cast(Some(false)).refusal().is_none());
}

/// The indices of a gather are integers: the walk refuses the class of any other column at the
/// parameter that holds them, and takes an integer of every width and a list literal.
#[test]
fn a_gather_is_refused_indices_that_are_no_integer() {
    let table = schema([
        ("i8", Dtype::Int8),
        ("i64", Dtype::Int64),
        ("u32", Dtype::UInt32),
        ("fl", Dtype::Float64),
        ("t", Dtype::String),
        ("b", Dtype::Boolean),
        ("d", Dtype::Date),
        ("l", Dtype::List(Box::new(Dtype::Int64))),
    ]);
    let gather = |indices: Value| {
        rule_over(
            &one("LazyFrame.gather", json!({ "indices": indices })),
            &table,
        )
    };
    for integer in ["i8", "i64", "u32"] {
        assert_eq!(gather(column_argument(integer)), None, "{integer}");
    }
    assert_eq!(gather(crate::support::integer_literal(1)), None);
    assert_eq!(
        gather(json!({ "list": [{ "integer": 0 }, { "integer": 2 }] })),
        None
    );
    for other in ["fl", "t", "b", "d", "l"] {
        assert_eq!(
            gather(column_argument(other)),
            Some((
                "gather-indices-are-whole-numbers".to_owned(),
                "step \"s\", indices".to_owned()
            )),
            "{other}"
        );
    }
    // A float literal is a float, which Polars takes no more than a column
    // of one.
    assert_eq!(
        gather(expression_from(
            call("polars.lit", json!({ "value": { "float": 1.5 } })),
            Vec::new()
        ))
        .map(|(rule, _)| rule),
        Some("gather-indices-are-whole-numbers".to_owned())
    );
}

/// `set_sorted` looks up the first column it names, those of `column` and then those of
/// `more_columns`, and no other: Python Polars 2.2.0 refuses a first name that the table lacks,
/// `"zz" not found`, and takes a later one. It reads a name of the form `^...$` as it is written.
/// The Booleans are refused before the column, as the binding refuses them before Polars is asked.
#[test]
fn set_sorted_is_refused_a_first_column_the_table_lacks_and_no_later_one() {
    let table = schema([("k", Dtype::Int64), ("^a$", Dtype::Int64)]);
    let sorted = |given: Value| rule_over(&one("LazyFrame.set_sorted", given), &table);
    let lacking = |parameter: &str| {
        Some((
            "first-sorted-column-is-in-the-table".to_owned(),
            format!("step \"s\", {parameter}"),
        ))
    };
    let more = |names: &[&str]| json!({ "list": names.iter().map(|name| columns(&[name])).collect::<Vec<_>>() });
    assert_eq!(
        sorted(json!({ "column": columns(&["zz"]) })),
        lacking("column")
    );
    assert_eq!(
        sorted(json!({ "column": columns(&["zz", "k"]) })),
        lacking("column")
    );
    assert_eq!(
        sorted(json!({ "column": columns(&[]), "more_columns": more(&["zz", "k"]) })),
        lacking("more_columns")
    );
    assert_eq!(
        sorted(json!({ "column": columns(&["^k$"]) })),
        lacking("column")
    );
    assert_eq!(sorted(json!({ "column": columns(&["^a$"]) })), None);
    assert_eq!(sorted(json!({ "column": columns(&["k", "zz"]) })), None);
    assert_eq!(
        sorted(json!({ "column": columns(&["k"]), "more_columns": more(&["zz"]) })),
        None
    );
    assert_eq!(
        sorted(json!({ "column": columns(&[]), "more_columns": more(&["k", "zz"]) })),
        None
    );
    assert_eq!(sorted(json!({ "column": columns(&[]) })), None);
    let walk = walked_over(
        &one(
            "LazyFrame.set_sorted",
            json!({ "column": columns(&["zz"]) }),
        ),
        &table,
    );
    assert!(
        walk.refusal()
            .expect("refused")
            .refusal()
            .reason()
            .ends_with("\"zz\" not found"),
        "{:?}",
        walk.refusal()
    );
    let booleans = json!({ "column": columns(&["zz"]), "descending": { "list": [
        { "boolean": true }, { "boolean": true }
    ] } });
    assert_eq!(
        sorted(booleans).map(|(rule, _)| rule),
        Some("key-flags-are-one-for-each-key".to_owned())
    );
}

/// The walk of an `update` of `left` by a table `other` of the schema `right`, or by one that is
/// not connected.
fn update_of(
    left: &dageist_engine_contract::Schema,
    right: Option<dageist_engine_contract::Schema>,
    mut arguments: Value,
) -> dageist_editor::document::Walk {
    arguments["other"] = json!({ "table": "other" });
    let document = Document::read(
        &one("LazyFrame.update", arguments),
        TimeZonePolicy::Validate,
    )
    .expect("a document");
    let mut inputs = Inputs::new();
    if let Some(right) = right {
        inputs
            .add_frame("other", "Other", &fixture_engine().frame(right))
            .expect("a first input");
    }
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    document.steps()[0]
        .walk(
            0,
            left,
            &inputs.facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the in-process engine answers")
}

fn keys(names: &[&str]) -> Value {
    json!({ "list": names.iter().map(|name| columns(&[name])).collect::<Vec<_>>() })
}

#[test]
fn an_update_takes_its_keys_in_on_or_paired_in_left_on_and_right_on_each_once() {
    let table = schema([("k", Dtype::Int64), ("j", Dtype::Int64)]);
    let rule = |arguments: Value| rule_of(&update_of(&table, Some(table.clone()), arguments));
    let paired = |parameter: &str| {
        Some((
            "update-keys-are-paired".to_owned(),
            format!("step \"s\", {parameter}"),
        ))
    };
    let repeated = |parameter: &str| {
        Some((
            "update-key-names-are-not-repeated".to_owned(),
            format!("step \"s\", {parameter}"),
        ))
    };
    assert_eq!(rule(json!({})), None);
    assert_eq!(rule(json!({ "on": keys(&["k", "j"]) })), None);
    assert_eq!(
        rule(json!({ "left_on": keys(&["k"]), "right_on": keys(&["j"]) })),
        None
    );
    assert_eq!(
        rule(json!({ "on": keys(&["k"]), "left_on": keys(&["k"]) })),
        paired("left_on")
    );
    assert_eq!(
        rule(json!({ "on": keys(&["k"]), "right_on": keys(&["k"]) })),
        paired("right_on")
    );
    assert_eq!(rule(json!({ "left_on": keys(&["k"]) })), paired("left_on"));
    assert_eq!(
        rule(json!({ "right_on": keys(&["k"]) })),
        paired("right_on")
    );
    assert_eq!(
        rule(json!({ "left_on": keys(&["k", "j"]), "right_on": keys(&["k"]) })),
        paired("right_on")
    );
    assert_eq!(rule(json!({ "on": keys(&["k", "k"]) })), repeated("on"));
    assert_eq!(
        rule(json!({ "left_on": keys(&["k", "k"]), "right_on": keys(&["k", "j"]) })),
        repeated("left_on")
    );
    assert_eq!(
        rule(json!({ "left_on": keys(&["k", "j"]), "right_on": keys(&["j", "j"]) })),
        repeated("right_on")
    );
}

/// The columns of both tables that no right key names are judged by their two dtypes.
#[test]
fn an_update_is_judged_by_the_supertype_of_each_column_that_both_tables_hold() {
    let opaque = |name: &str| Dtype::Unclassified {
        name: name.to_owned(),
        display: name.to_lowercase(),
    };
    let structure = |name: &str| Dtype::Struct(vec![Field::new(name, Dtype::Int64)]);
    let on_k = || json!({ "on": keys(&["k"]) });
    // The walk of an update of `v` of the dtype `left` by a `v` of the dtype `right`.
    let walk_of = |left: Dtype, right: Dtype| {
        let table = schema([("k", Dtype::Int64), ("v", left)]);
        let other = schema([("k", Dtype::Int64), ("v", right)]);
        update_of(&table, Some(other), on_k())
    };
    let refused = |left: Dtype, right: Dtype| {
        let walk = walk_of(left, right);
        let found = walk.refusal().expect("refused");
        assert_eq!(found.column(), Some("v"));
        assert_eq!(found.location().to_string(), "step \"s\", other");
        rule_of(&walk).expect("refused").0
    };
    let allowed = |left: Dtype, right: Dtype| {
        let walk = walk_of(left, right);
        assert_eq!(walk.refusal(), None);
        assert_eq!(walk.not_known(), None);
    };
    allowed(Dtype::Int8, Dtype::Int64);
    allowed(Dtype::String, opaque("Categorical"));
    allowed(opaque("Enum"), opaque("Enum"));
    allowed(Dtype::Null, Dtype::Binary);
    assert_eq!(
        refused(Dtype::Int64, Dtype::Binary),
        "update-columns-share-a-dtype"
    );
    // A binary beside a list or an array of a dtype without a class, in either table.
    let listed = |inner: Dtype| Dtype::List(Box::new(inner));
    for beside in [
        listed(listed(Dtype::Int64)),
        listed(structure("x")),
        Dtype::Array(Box::new(Dtype::Array(Box::new(Dtype::Int64), 2)), 2),
        listed(listed(Dtype::Binary)),
    ] {
        assert_eq!(
            refused(beside.clone(), Dtype::Binary),
            "update-columns-share-a-dtype"
        );
        assert_eq!(
            refused(Dtype::Binary, beside),
            "update-columns-share-a-dtype"
        );
    }
    assert_eq!(
        refused(structure("x"), structure("z")),
        "update-columns-share-a-dtype"
    );
    assert_eq!(
        refused(
            Dtype::List(Box::new(structure("x"))),
            Dtype::List(Box::new(structure("z")))
        ),
        "update-columns-share-a-dtype"
    );
    // What the tables say of `polars.coalesce` of the two: no supertype of a list and an integer
    // at schema resolution, and none of a `Duration` and a `String` on the rows.
    let list = Dtype::List(Box::new(Dtype::Int64));
    assert_eq!(refused(Dtype::Int64, list), "Polars(SchemaResolution)");
    assert_eq!(
        refused(Dtype::Duration(TimeUnit::Microseconds), Dtype::String),
        "Polars(Execution)"
    );
    // The tables do not say the supertype of an 8-bit integer and a decimal.
    let walk = walk_of(Dtype::Int8, Dtype::Decimal(10, 2));
    assert_eq!(walk.refusal(), None);
    assert!(walk.not_known().is_some());
}

#[test]
fn an_update_judges_no_column_of_a_right_key_and_every_shared_column_by_the_row_index() {
    let table = schema([("k", Dtype::Int64), ("a", Dtype::Int64)]);
    let other = schema([
        ("k", Dtype::List(Box::new(Dtype::Int64))),
        ("a", Dtype::Int64),
    ]);
    // `k` is the key, whose dtypes Polars judges as it joins; by the row index it is a column
    // that both tables hold, which has no supertype.
    let keyed = update_of(&table, Some(other.clone()), json!({ "on": keys(&["k"]) }));
    assert_eq!(keyed.refusal(), None);
    let by_index = update_of(&table, Some(other.clone()), json!({}));
    assert!(by_index.refusal().is_some());
    // A right key under another name than the left one leaves the column of the left key's name
    // one of both tables.
    let renamed = update_of(
        &table,
        Some(other),
        json!({ "left_on": keys(&["k"]), "right_on": keys(&["a"]) }),
    );
    assert!(renamed.refusal().is_some());
    let unconnected = update_of(&table, None, json!({ "on": keys(&["k"]) }));
    assert_eq!(unconnected.refusal(), None);
    assert!(unconnected.not_known().is_some());
}

/// Each clause of the three rules of `update` is dageist's words of the case, so it is the detail
/// of the refusal, and Polars' own error is none of it.
#[test]
fn a_refusal_of_update_shows_its_clause_as_its_detail_and_quotes_no_error_of_polars() {
    let table = schema([("k", Dtype::Int64), ("j", Dtype::Int64)]);
    let parts = |left: &dageist_engine_contract::Schema,
                 right: dageist_engine_contract::Schema,
                 arguments: Value| {
        let walk = update_of(left, Some(right), arguments);
        let refusal = walk.refusal().expect("refused").refusal().clone();
        let parts = reason_parts(&refusal);
        let RefusalSource::Rule(rule) = refusal.source() else {
            panic!("no rule: {refusal}");
        };
        assert_eq!(parts.statement(), Some(rule_statement(rule)), "{refusal}");
        (
            rule.name(),
            parts.detail().map(str::to_owned),
            parts.polars().map(str::to_owned),
        )
    };
    let keyed = |arguments: Value| parts(&table, table.clone(), arguments);
    let detail = |name: &'static str, words: &str| (name, Some(words.to_owned()), None);
    let paired = |words| detail("update-keys-are-paired", words);
    let beside = "cannot use 'on' in conjunction with 'left_on' or 'right_on'";
    assert_eq!(
        keyed(json!({ "on": keys(&["k"]), "left_on": keys(&["k"]) })),
        paired(beside)
    );
    assert_eq!(
        keyed(json!({ "on": keys(&["k"]), "right_on": keys(&["k"]) })),
        paired(beside)
    );
    assert_eq!(
        keyed(json!({ "on": keys(&["k"]), "left_on": keys(&["k"]), "right_on": keys(&["k"]) })),
        paired(beside)
    );
    assert_eq!(
        keyed(json!({ "left_on": keys(&["k"]) })),
        paired("missing join columns for right frame")
    );
    assert_eq!(
        keyed(json!({ "right_on": keys(&["k"]) })),
        paired("missing join columns for left frame")
    );
    assert_eq!(
        keyed(json!({ "left_on": keys(&["k", "j"]), "right_on": keys(&["k"]) })),
        paired("the number of columns given as join key (left: 2, right:1) should be equal")
    );
    let repeated = |words| detail("update-key-names-are-not-repeated", words);
    assert_eq!(
        keyed(json!({ "on": keys(&["k", "k"]) })),
        repeated("`on` writes `k` twice")
    );
    assert_eq!(
        keyed(json!({ "left_on": keys(&["j", "j"]), "right_on": keys(&["k", "j"]) })),
        repeated("`left_on` writes `j` twice")
    );
    assert_eq!(
        keyed(json!({ "left_on": keys(&["k", "j"]), "right_on": keys(&["j", "j"]) })),
        repeated("`right_on` writes `j` twice")
    );
    // The columns: the supertype is asked of `v`, the column of the second table first.
    let columns = |left: Dtype, right: Dtype| {
        parts(
            &schema([("k", Dtype::Int64), ("v", left)]),
            schema([("k", Dtype::Int64), ("v", right)]),
            json!({ "on": keys(&["k"]) }),
        )
    };
    let structure = |name: &str| Dtype::Struct(vec![Field::new(name, Dtype::Int64)]);
    let shared = |words| detail("update-columns-share-a-dtype", words);
    assert_eq!(
        columns(Dtype::Int64, Dtype::Binary),
        shared("failed to determine supertype of binary and i64")
    );
    assert_eq!(
        columns(structure("x"), structure("z")),
        shared("failed to determine supertype of struct[1] and struct[1]")
    );
}

/// The walk of a `match_to_schema` of `source` given `arguments`, as the rule it is refused by and
/// where, or `None` where it is not refused.
fn matched(source: &dageist_engine_contract::Schema, arguments: Value) -> Option<(String, String)> {
    rule_over(&one("LazyFrame.match_to_schema", arguments), source)
}

fn refused_at(rule: &str, location: &str) -> Option<(String, String)> {
    Some((rule.to_owned(), format!("step \"s\", {location}")))
}

/// Python Polars 2.2.0 refuses `match_to_schema` of a column whose dtype it does not cast, at
/// once, then the columns the table lacks where `missing_columns` raises them, and then those of
/// the table that the schema lacks where `extra_columns` raises them. A table that is as the schema
/// says is given back.
#[test]
fn a_match_to_schema_is_refused_as_polars_orders_its_checks() {
    let table = schema([("a", Dtype::Int32), ("b", Dtype::String)]);
    let dtypes = |given: &[(&str, &str)]| json!({ "schema": pairs_of(given) });
    let casts = "matched-column-casts-to-its-dtype";
    let missing = "schema-columns-are-in-the-table";
    let extra = "table-columns-are-in-the-schema";
    assert_eq!(
        matched(&table, dtypes(&[("a", "Int32"), ("b", "String")])),
        None
    );
    assert_eq!(
        matched(&table, dtypes(&[("b", "String"), ("a", "Int32")])),
        None
    );
    assert_eq!(
        matched(&table, dtypes(&[("a", "String"), ("b", "String")])),
        refused_at(casts, "schema entry 1 value")
    );
    // A column the table lacks before one whose dtype is refused: the dtype is refused first.
    assert_eq!(
        matched(&table, dtypes(&[("c", "Int64"), ("a", "String")])),
        refused_at(casts, "schema entry 2 value")
    );
    assert_eq!(
        matched(&table, dtypes(&[("a", "Int32"), ("c", "Int64")])),
        refused_at(missing, "schema entry 2 key")
    );
    assert_eq!(
        matched(&table, dtypes(&[("a", "Int32")])),
        refused_at(extra, "schema")
    );
    assert_eq!(matched(&table, dtypes(&[])), refused_at(extra, "schema"));
    assert_eq!(matched(&schema::<0>([]), dtypes(&[])), None);
    let policies = |missing_columns: &str, extra_columns: &str| {
        json!({
            "schema": pairs_of(&[("a", "Int32"), ("c", "Int64")]),
            "missing_columns": { "choice": missing_columns },
            "extra_columns": { "choice": extra_columns },
        })
    };
    assert_eq!(matched(&table, policies("insert", "ignore")), None);
    assert_eq!(
        matched(&table, policies("insert", "raise")),
        refused_at(extra, "schema")
    );
    assert_eq!(
        matched(&table, policies("raise", "ignore")),
        refused_at(missing, "schema entry 2 key")
    );
    // A name given twice stands where it is first given and has the last dtype.
    assert_eq!(
        matched(
            &table,
            dtypes(&[("a", "String"), ("b", "String"), ("a", "Int32")])
        ),
        None
    );
    assert_eq!(
        matched(
            &table,
            dtypes(&[("a", "Int32"), ("b", "String"), ("a", "String")])
        ),
        refused_at(casts, "schema entry 3 value")
    );
    let walk = walked_over(
        &one(
            "LazyFrame.match_to_schema",
            json!({ "schema": pairs_of(&[("c", "Int64"), ("d", "Int64")]) }),
        ),
        &table,
    );
    let reason = walk
        .refusal()
        .expect("refused")
        .refusal()
        .reason()
        .to_owned();
    assert!(
        reason.ends_with("the table has no column \"c\", \"d\""),
        "{reason}"
    );
    let walk = walked_over(
        &one(
            "LazyFrame.match_to_schema",
            json!({ "schema": pairs_of(&[]) }),
        ),
        &table,
    );
    let refusal = walk.refusal().expect("refused");
    assert_eq!(refusal.column(), Some("a"));
    assert!(
        refusal
            .refusal()
            .reason()
            .ends_with("`schema` has no column \"a\", \"b\""),
        "{:?}",
        refusal.refusal().reason()
    );
}

/// The dtypes Python Polars 2.2.0 casts a column of `match_to_schema` between, each derived by
/// calling it: from `Null`; between a naive `Datetime` and one in `UTC` of one time unit; to a
/// wider integer that holds every value under `integer_cast="upcast"`, and to a wider float under
/// `float_cast="upcast"`; and a `List` by its inner dtype.
#[test]
fn a_match_to_schema_casts_the_dtypes_polars_casts() {
    let datetime =
        |unit: TimeUnit, zone: Option<&str>| Dtype::Datetime(unit, zone.map(str::to_owned));
    let micros = TimeUnit::Microseconds;
    let list = |inner: Dtype| Dtype::List(Box::new(inner));
    let naive = "Datetime(time_unit='us', time_zone=None)";
    let utc = "Datetime(time_unit='us', time_zone='UTC')";
    // Each the column's dtype, the dtype of the schema, and whether it is cast with no option,
    // with `integer_cast="upcast"` alone and with `float_cast="upcast"` alone.
    let cases: [(Dtype, &str, [bool; 3]); 22] = [
        (Dtype::Int32, "Int32", [true, true, true]),
        (Dtype::Null, "Int32", [true, true, true]),
        (Dtype::Null, "List(Int64)", [true, true, true]),
        (Dtype::Int8, "Int64", [false, true, false]),
        (Dtype::Int64, "Int32", [false, false, false]),
        (Dtype::UInt32, "Int64", [false, true, false]),
        (Dtype::UInt64, "Int64", [false, false, false]),
        (Dtype::UInt64, "Int128", [false, true, false]),
        (Dtype::UInt128, "Int128", [false, false, false]),
        (Dtype::Int8, "UInt64", [false, false, false]),
        (Dtype::UInt8, "UInt16", [false, true, false]),
        (Dtype::Int32, "Float64", [false, false, false]),
        (Dtype::Float32, "Float64", [false, false, true]),
        (Dtype::Float64, "Float32", [false, false, false]),
        (datetime(micros, None), utc, [true, true, true]),
        (datetime(micros, Some("UTC")), naive, [true, true, true]),
        (
            datetime(micros, Some("Etc/UTC")),
            naive,
            [false, false, false],
        ),
        (
            datetime(TimeUnit::Milliseconds, None),
            naive,
            [false, false, false],
        ),
        (list(Dtype::Int8), "List(Int64)", [false, true, false]),
        (list(Dtype::Null), "List(Int64)", [true, true, true]),
        (Dtype::Int64, "List(Int64)", [false, false, false]),
        (Dtype::Date, naive, [false, false, false]),
    ];
    for (incoming, target, cast) in cases {
        let table = schema([("v", incoming.clone())]);
        let under = |option: Option<&str>| {
            let mut arguments = json!({ "schema": pairs_of(&[("v", target)]) });
            if let Some(option) = option {
                arguments[option] = json!({ "choice": "upcast" });
            }
            matched(&table, arguments).is_none()
        };
        assert_eq!(
            [
                under(None),
                under(Some("integer_cast")),
                under(Some("float_cast")),
            ],
            cast,
            "{incoming} to {target}"
        );
    }
}
