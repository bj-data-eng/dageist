//! The shared oracle's diagnostic when a Polars call panics.

dageist_polars::declare_polars_allocator!();

use dageist_editor::document::Document;
use dageist_engine_contract::TimeZonePolicy;
use dageist_polars_fuzz::ask::{self, Connected};
use dageist_polars_fuzz::doc::{
    self, call, column_call, document, expression_from, float_literal, integer_literal, many, step,
};
use polars::prelude::{
    DataFrame, DataType, Engine, IntoLazy, IntoSeries, ListChunked, NamedFrom, Series, col, df,
};
use serde_json::{Value, json};

#[test]
#[should_panic(
    expected = "Polars panicked when it was asked of the step \"bad\" of LazyFrame.select: a thread broke"
)]
fn a_panic_of_polars_when_it_is_asked_of_a_step_fails_the_test_and_names_the_step() {
    let document = Document::read(
        &document(vec![step(
            "bad",
            "LazyFrame.select",
            json!({ "exprs": many(vec![doc::column("document_id")]) }),
        )]),
        TimeZonePolicy::Validate,
    )
    .expect("a document");
    ask::guarded(&document.steps()[0], || panic!("a thread broke"));
}

/// The step that selects `a` followed by a call of the sample `entry` that draws with replacement
/// and is given `size` as the argument `parameter`.
fn replacing_step(entry: &str, parameter: &str, size: Value) -> dageist_editor::document::Step {
    let arguments = json!({ parameter: size, "with_replacement": doc::boolean(true) });
    let text = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression_from(column_call("a"), vec![call(entry, arguments)])]) }),
    )]);
    Document::read(&text, TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .clone()
}

/// A table of three rows whose column `a` is what `entry` follows: integers, or lists of them.
fn table_for(entry: &str) -> DataFrame {
    let column = if entry == "Expr.list.sample" {
        ListChunked::from_iter([
            Some(Series::new("".into(), [1_i64, 2])),
            Some(Series::new("".into(), [3_i64])),
            None,
        ])
        .into_series()
        .with_name("a".into())
    } else {
        Series::new("a".into(), [1_i64, 2, 3])
    };
    DataFrame::new(3, vec![column.into()]).expect("a table")
}

/// Sizes past what the grids and the campaigns ask of a sample with replacement, on a table of
/// three rows: 1,001 values, which is past 16 times what the sample follows, and a fraction of 3.5,
/// which is past 3. They are no bound of the guard, which holds far less; they are small so that,
/// were the guard not wired, Polars would draw that many values and no more.
fn sizes_past_what_is_asked() -> [(&'static str, Value); 2] {
    [
        ("n", integer_literal(1_001)),
        ("fraction", float_literal(3.5)),
    ]
}

#[test]
fn a_sample_past_what_is_asked_is_no_plan_no_schema_and_no_rows() {
    for entry in ["Expr.sample", "Expr.list.sample"] {
        for (parameter, size) in sizes_past_what_is_asked() {
            let given = replacing_step(entry, parameter, size);
            let table = table_for(entry);
            let connected = Connected::tables(&|_| None);
            let resolved =
                ask::resolve_schema(&given, 0, &table, connected).expect("a schema resolution");
            let refused = resolved.schema.expect_err("a refusal");
            assert_eq!(refused.reason, doc::SAMPLE_NOT_ASKED, "{entry} {parameter}");
            assert!(refused.at_build, "{entry} {parameter}");
            assert!(resolved.traces.is_empty(), "{entry} {parameter}");
            let schema = ask::schema_of(&given, 0, &table, connected).expect("a schema");
            assert_eq!(
                schema.expect_err("a refusal").reason,
                doc::SAMPLE_NOT_ASKED,
                "{entry} {parameter}"
            );
            for engine in [Engine::Auto, Engine::InMemory, Engine::Streaming] {
                assert_eq!(
                    ask::collect_on(engine, &given, 0, &table, connected, 10)
                        .err()
                        .as_deref(),
                    Some(doc::SAMPLE_NOT_ASKED),
                    "{entry} {parameter}"
                );
            }
            assert_eq!(
                ask::collect(&given, 0, &table, connected, 10)
                    .err()
                    .as_deref(),
                Some(doc::SAMPLE_NOT_ASKED)
            );
            assert_eq!(
                ask::refusal_of(&given, 0, &table, connected).as_deref(),
                Some(doc::SAMPLE_NOT_ASKED)
            );
        }
    }
}

#[test]
fn a_sample_within_what_is_asked_is_asked_of_polars() {
    for entry in ["Expr.sample", "Expr.list.sample"] {
        let given = replacing_step(entry, "n", integer_literal(2));
        let table = table_for(entry);
        let connected = Connected::tables(&|_| None);
        let rows = ask::collect(&given, 0, &table, connected, 10).expect("rows");
        // The sample of the column is two values. `list.sample` gives one value per row, the sample
        // of its sub-list.
        let expected = if entry == "Expr.sample" { 2 } else { 3 };
        assert_eq!(rows.height(), expected, "{entry}");
    }
}

/// The step that selects the range for each row `entry` given `arguments`.
fn range_step(entry: &str, arguments: Value) -> dageist_editor::document::Step {
    let text = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression_from(call(entry, arguments), Vec::new())]) }),
    )]);
    Document::read(&text, TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .clone()
}

/// Ranges for each row that the guard holds on a table of three rows: a bound that it cannot read,
/// the sum of `a`, which is 6, and 40,000 values a row, which is just past the 100,000 values of a
/// case. Were the guard not wired, Polars would make 18 values or 120,000.
fn ranges_past_what_is_asked() -> [(&'static str, Value); 3] {
    let sum = doc::then(doc::column("a"), [call("Expr.sum", json!({}))]);
    [
        (
            "polars.int_ranges",
            json!({ "start": integer_literal(0), "end": sum }),
        ),
        (
            "polars.int_ranges",
            json!({ "start": integer_literal(0), "end": integer_literal(40_000) }),
        ),
        (
            "polars.linear_spaces",
            json!({
                "start": integer_literal(0),
                "end": integer_literal(1),
                "num_samples": integer_literal(40_000),
            }),
        ),
    ]
}

#[test]
fn a_range_past_what_is_asked_is_no_plan_no_schema_and_no_rows() {
    for (entry, arguments) in ranges_past_what_is_asked() {
        let given = range_step(entry, arguments);
        let table = table_for(entry);
        let connected = Connected::tables(&|_| None);
        let resolved =
            ask::resolve_schema(&given, 0, &table, connected).expect("a schema resolution");
        let refused = resolved.schema.expect_err("a refusal");
        assert_eq!(refused.reason, doc::RANGE_NOT_ASKED, "{entry}");
        assert!(refused.at_build, "{entry}");
        assert!(resolved.traces.is_empty(), "{entry}");
        let schema = ask::schema_of(&given, 0, &table, connected).expect("a schema");
        assert_eq!(
            schema.expect_err("a refusal").reason,
            doc::RANGE_NOT_ASKED,
            "{entry}"
        );
        for engine in [Engine::Auto, Engine::InMemory, Engine::Streaming] {
            assert_eq!(
                ask::collect_on(engine, &given, 0, &table, connected, 10)
                    .err()
                    .as_deref(),
                Some(doc::RANGE_NOT_ASKED),
                "{entry}"
            );
        }
        assert_eq!(
            ask::refusal_of(&given, 0, &table, connected).as_deref(),
            Some(doc::RANGE_NOT_ASKED),
            "{entry}"
        );
    }
}

#[test]
fn a_plan_of_several_steps_holds_every_range_for_each_row() {
    // The rows that a step leaves are not known to the guard, so even a small range is held.
    let given = range_step(
        "polars.int_ranges",
        json!({ "start": integer_literal(0), "end": integer_literal(3) }),
    );
    let table = table_for("polars.int_ranges");
    let connected = Connected::tables(&|_| None);
    assert_eq!(
        ask::collect_plan_on(
            Engine::Auto,
            std::slice::from_ref(&given),
            &table,
            connected,
            10
        )
        .err()
        .as_deref(),
        Some(doc::RANGE_NOT_ASKED)
    );
    // Alone it is asked.
    let rows = ask::collect(&given, 0, &table, connected, 10).expect("rows");
    assert_eq!(rows.height(), 1);
}

/// The step that selects `a` repeated by `by`.
fn repeating_step(by: Value) -> dageist_editor::document::Step {
    let text = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression_from(
            column_call("a"),
            vec![call("Expr.repeat_by", json!({ "by": by }))],
        )]) }),
    )]);
    Document::read(&text, TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .clone()
}

/// Counts that the guard holds on a table of three rows: one it cannot read, `a` times 1, and
/// 400,000, just past the 1,000,000 values of a case. Were the guard not wired, Polars would make
/// 18 values or 1,200,000.
fn repeats_past_what_is_asked() -> [Value; 2] {
    let product = doc::then(
        doc::column("a"),
        [call("Expr.mul", json!({ "other": integer_literal(1) }))],
    );
    [product, integer_literal(400_000)]
}

#[test]
fn a_repeat_by_past_what_is_asked_is_no_plan_no_schema_and_no_rows() {
    for by in repeats_past_what_is_asked() {
        let given = repeating_step(by.clone());
        let table = table_for("Expr.repeat_by");
        let connected = Connected::tables(&|_| None);
        let resolved =
            ask::resolve_schema(&given, 0, &table, connected).expect("a schema resolution");
        let refused = resolved.schema.expect_err("a refusal");
        assert_eq!(refused.reason, doc::REPEAT_NOT_ASKED, "{by}");
        assert!(refused.at_build, "{by}");
        assert!(resolved.traces.is_empty(), "{by}");
        let schema = ask::schema_of(&given, 0, &table, connected).expect("a schema");
        assert_eq!(
            schema.expect_err("a refusal").reason,
            doc::REPEAT_NOT_ASKED,
            "{by}"
        );
        for engine in [Engine::Auto, Engine::InMemory, Engine::Streaming] {
            assert_eq!(
                ask::collect_on(engine, &given, 0, &table, connected, 10)
                    .err()
                    .as_deref(),
                Some(doc::REPEAT_NOT_ASKED),
                "{by}"
            );
        }
        assert_eq!(
            ask::refusal_of(&given, 0, &table, connected).as_deref(),
            Some(doc::REPEAT_NOT_ASKED),
            "{by}"
        );
    }
}

#[test]
fn a_plan_of_several_steps_holds_every_repeat_by() {
    // The rows that a step leaves are not known to the guard, so even a small count is held.
    let given = repeating_step(integer_literal(2));
    let table = table_for("Expr.repeat_by");
    let connected = Connected::tables(&|_| None);
    assert_eq!(
        ask::collect_plan_on(
            Engine::Auto,
            std::slice::from_ref(&given),
            &table,
            connected,
            10
        )
        .err()
        .as_deref(),
        Some(doc::REPEAT_NOT_ASKED)
    );
    // Alone it is asked.
    let rows = ask::collect(&given, 0, &table, connected, 10).expect("rows");
    assert_eq!(rows.height(), 3);
}

/// The step that selects `a` followed by `method`.
fn shaping_step(method: Value) -> dageist_editor::document::Step {
    let text = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression_from(column_call("a"), vec![method])]) }),
    )]);
    Document::read(&text, TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .clone()
}

/// `reshape` given `dimensions`.
fn reshape_to(dimensions: [i64; 2]) -> Value {
    call(
        "Expr.reshape",
        json!({ "dimensions": { "list": dimensions.map(integer_literal_of_a_list) } }),
    )
}

/// An item of a list of integers.
fn integer_literal_of_a_list(integer: i64) -> Value {
    json!({ "integer": integer })
}

/// Calls that the guard holds on a table of three rows: 3,334 rows of a zero dimension, and as
/// many bins, which the three rows that evaluate them make 10,002 values, just past the 10,000 of
/// a case. Were the guard not wired, Polars would refuse the three values, or make a few thousand
/// bins.
fn shapes_past_what_is_asked() -> [Value; 2] {
    [
        reshape_to([3_334, 0]),
        call("Expr.hist", json!({ "bin_count": { "integer": 3_334 } })),
    ]
}

#[test]
fn a_shape_past_what_is_asked_is_no_plan_no_schema_and_no_rows() {
    for method in shapes_past_what_is_asked() {
        let given = shaping_step(method.clone());
        let table = table_for("Expr.reshape");
        let connected = Connected::tables(&|_| None);
        let resolved =
            ask::resolve_schema(&given, 0, &table, connected).expect("a schema resolution");
        let refused = resolved.schema.expect_err("a refusal");
        assert_eq!(refused.reason, doc::SHAPE_NOT_ASKED, "{method}");
        assert!(refused.at_build, "{method}");
        assert!(resolved.traces.is_empty(), "{method}");
        let schema = ask::schema_of(&given, 0, &table, connected).expect("a schema");
        assert_eq!(
            schema.expect_err("a refusal").reason,
            doc::SHAPE_NOT_ASKED,
            "{method}"
        );
        for engine in [Engine::Auto, Engine::InMemory, Engine::Streaming] {
            assert_eq!(
                ask::collect_on(engine, &given, 0, &table, connected, 10)
                    .err()
                    .as_deref(),
                Some(doc::SHAPE_NOT_ASKED),
                "{method}"
            );
        }
        assert_eq!(
            ask::refusal_of(&given, 0, &table, connected).as_deref(),
            Some(doc::SHAPE_NOT_ASKED),
            "{method}"
        );
    }
}

#[test]
fn a_plan_of_several_steps_holds_every_shape() {
    // The rows that a step leaves are not known to the guard, so even a small shape is held. One
    // row of a zero dimension is made of a column of no value.
    let given = shaping_step(reshape_to([1, 0]));
    let table = table_for("Expr.reshape").clear();
    let connected = Connected::tables(&|_| None);
    assert_eq!(
        ask::collect_plan_on(
            Engine::Auto,
            std::slice::from_ref(&given),
            &table,
            connected,
            10
        )
        .err()
        .as_deref(),
        Some(doc::SHAPE_NOT_ASKED)
    );
    // Alone it is asked.
    let rows = ask::collect(&given, 0, &table, connected, 10).expect("rows");
    assert_eq!(rows.height(), 1);
}

/// A pivot of the values of the columns `values`, whose aggregate is `element().sum().first()`.
fn pivoting_step(values: &[&str]) -> dageist_editor::document::Step {
    let aggregate = expression_from(
        call("polars.element", json!({})),
        vec![call("Expr.sum", json!({})), call("Expr.first", json!({}))],
    );
    let text = document(vec![step(
        "s",
        "LazyFrame.pivot",
        json!({
            "on": { "columns": ["on"] },
            "on_columns": { "table": "made" },
            "index": { "columns": ["index"] },
            "values": { "columns": values },
            "aggregate_function": aggregate,
        }),
    )]);
    Document::read(&text, TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .clone()
}

#[test]
fn an_expression_of_element_in_a_pivot_is_given_the_dtypes_of_the_values_it_reads() {
    let table = df!(
        "on" => ["x"],
        "index" => [1_i64],
        "small" => [1_i32],
        "other" => [1_i32],
    )
    .expect("a table")
    .lazy()
    .with_column(col("small").cast(DataType::Int8))
    .collect()
    .expect("an integer cast to Int8");
    let made = |_: &str| Some(df!("on" => ["x"]).expect("the values").lazy());
    // Polars sums an `Int8` into an `Int64`, so that the root has the dtype of the values and the
    // calls after it that of their sum.
    let asked = ask::resolve_schema(
        &pivoting_step(&["small"]),
        0,
        &table,
        Connected::tables(&made),
    )
    .expect("a schema resolution");
    let [aggregate] = asked.traces.as_slice() else {
        panic!("one expression: {:?}", asked.traces);
    };
    let dtype = |said: &ask::Said| match said {
        ask::Said::Dtype(dtype, ..) => Some(dtype.clone()),
        _ => None,
    };
    assert_eq!(dtype(&aggregate.root), Some(DataType::Int8));
    assert_eq!(
        aggregate.methods.iter().map(dtype).collect::<Vec<_>>(),
        [Some(DataType::Int64), Some(DataType::Int64)]
    );
    // Values of two columns give `element()` no one dtype.
    let asked = ask::resolve_schema(
        &pivoting_step(&["small", "other"]),
        0,
        &table,
        Connected::tables(&made),
    )
    .expect("a schema resolution");
    let [aggregate] = asked.traces.as_slice() else {
        panic!("one expression: {:?}", asked.traces);
    };
    assert_eq!(aggregate.root, ask::Said::Unsaid);
    assert_eq!(aggregate.methods, [ask::Said::Unsaid, ask::Said::Unsaid]);
}

/// A pivot of the values of the columns `values`, whose aggregate is `root` followed by
/// `methods`.
fn pivoting(values: &[&str], root: Value, methods: Vec<Value>) -> dageist_editor::document::Step {
    let text = document(vec![step(
        "s",
        "LazyFrame.pivot",
        json!({
            "on": { "columns": ["on"] },
            "on_columns": { "table": "made" },
            "index": { "columns": ["index"] },
            "values": { "columns": values },
            "aggregate_function": expression_from(root, methods),
        }),
    )]);
    Document::read(&text, TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .clone()
}

#[test]
fn a_part_of_a_pivots_aggregate_that_reads_the_values_has_the_dtype_they_give() {
    let table = df!("on" => ["x"], "index" => [1_i64], "small" => [1_i32], "other" => [1_i32])
        .expect("a table")
        .lazy()
        .with_column(col("small").cast(DataType::Int8))
        .collect()
        .expect("an integer cast to Int8");
    let made = |_: &str| Some(df!("on" => ["x"]).expect("the values").lazy());
    // The dtypes of the parts of the one expression that is not the sum on its own.
    let parts = |values: &[&str], root: Value, methods: Vec<Value>| {
        let asked = ask::resolve_schema(
            &pivoting(values, root, methods),
            0,
            &table,
            Connected::tables(&made),
        )
        .expect("a schema resolution");
        let aggregate = asked.traces.last().expect("an expression").clone();
        std::iter::once(aggregate.root)
            .chain(aggregate.methods)
            .map(|said| match said {
                ask::Said::Dtype(dtype, ..) => Some(dtype),
                ask::Said::Unsaid => None,
                other => panic!("not said: {other:?}"),
            })
            .collect::<Vec<_>>()
    };
    let summed = || {
        call(
            "Expr.add",
            json!({ "other": expression_from(
                call("polars.element", json!({})),
                vec![call("Expr.sum", json!({}))],
            ) }),
        )
    };
    let one = || call("polars.lit", json!({ "value": { "integer": 1 } }));
    // A literal without an explicit dtype is `Int32` alone, and the sum of `Int8` is `Int64`.
    assert_eq!(
        parts(&["small"], one(), vec![summed()]),
        [Some(DataType::Int32), Some(DataType::Int64)]
    );
    // `first()` is the element in the body, and no column of the table.
    assert_eq!(
        parts(
            &["small"],
            call("polars.first", json!({})),
            vec![call("Expr.sum", json!({}))]
        ),
        [Some(DataType::Int8), Some(DataType::Int64)]
    );
    // Values of two columns whose sums have two dtypes give what reads them no one dtype.
    assert_eq!(
        parts(&["small", "other"], one(), vec![summed()]),
        [Some(DataType::Int32), None]
    );
}

#[test]
fn a_repeat_of_one_value_in_a_pivots_aggregate_past_what_is_asked_is_not_asked() {
    // One row and three columns evaluate the aggregate at most three times: 40,000 values each
    // are past the bound of 100,000.
    let table = df!("on" => ["x"], "index" => [1_i64], "value" => [1_i64]).expect("a table");
    let made = |_: &str| Some(df!("on" => ["x"]).expect("the values").lazy());
    let repeating = |count: i64| {
        pivoting(
            &["value"],
            call(
                "polars.ones",
                json!({ "n": expression_from(
                    call("polars.lit", json!({ "value": { "integer": count } })),
                    Vec::new(),
                ) }),
            ),
            vec![call("Expr.sum", json!({}))],
        )
    };
    let refusal =
        |count: i64| ask::refusal_of(&repeating(count), 0, &table, Connected::tables(&made));
    assert_eq!(refusal(3), None);
    assert_eq!(refusal(40_000).as_deref(), Some(doc::RANGE_NOT_ASKED));
}
