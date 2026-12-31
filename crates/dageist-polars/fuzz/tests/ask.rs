//! The shared oracle's diagnostic when a Polars call panics.

dageist_polars::declare_polars_allocator!();

use dageist_editor::document::Document;
use dageist_engine_contract::{
    Expression, RefusalSource, Rule, TimeZonePolicy, Value as ArgumentValue,
};
use dageist_polars_fuzz::ask::{self, Connected};
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::constant_body;
use dageist_polars_fuzz::doc::{
    self, call, column_call, document, expression_from, float_literal, integer_literal, many, step,
};
use dageist_polars_fuzz::judge::{Case, Connections, Outcome, Question};
use dageist_polars_fuzz::panics;
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{
    DataFrame, DataType, Engine, ExplodeOptions, IntoLazy, IntoSeries, ListChunked, NamedFrom,
    Series, TimeUnit as PolarsTimeUnit, col, df, lit,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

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

/// The entries that the sweep below cannot ask, each with why. Each is off the list, so the walk
/// refuses it in a body. A new entry that the sweep cannot ask fails the test until it stands
/// here or in the sweep.
const NOT_SWEPT: [(&str, &str); 6] = [
    (
        "Expr.exclude",
        "it gives every column of the table but those named, and a body gives one column",
    ),
    (
        "Expr.rolling",
        "no body holds it: the rule `rolling-stands-in-no-element-body` refuses it",
    ),
    (
        "Expr.struct.unnest",
        "it gives a column for each field of a struct, and a body gives one column",
    ),
    (
        "polars.all",
        "it gives every column of the table, and a body gives one column",
    ),
    (
        "polars.exclude",
        "it gives every column of the table but those named, and a body gives one column",
    ),
    (
        "polars.field",
        "it stands in an item of a struct body alone, which `struct.eval` and `struct.with_fields` \
         are asked with",
    ),
];

/// The dtypes that a `Dtype` parameter is given beside the dtype of the column.
const CAST_TO: [&str; 6] = [
    "Int64",
    "Float64",
    "String",
    "Boolean",
    "Categorical",
    "List(Int64)",
];

const ARITHMETIC_OF_NESTED: &str = "arithmetic of a `List` or an `Array` of `Null` panics, and of `Boolean` gives `UInt32` where Polars plans `Boolean`";
const BITS_OF_A_STRUCT: &str = "of a `Struct` it gives `Int64` where Polars plans the `Struct`";
const CUT_OF_ARRAYS: &str = "it panics on some `Array`s";
const NOT_IMPLEMENTED: &str = "it panics on an inner dtype that it does not implement";
const FLOAT_FOR_ANOTHER: &str =
    "of a dtype that it does not compute in it gives `Float64` where Polars plans that dtype";
const CAT_OF_ANOTHER: &str = "it panics on a dtype that is no `Categorical` or `Enum`";
const CATEGORIES_OF_A_VALUE: &str = "of a `String` beside a `Categorical` or `Enum` value it gives that dtype where Polars plans `String`";
const INNER_OF_A_LIST: &str = "it gives a `List` of another inner dtype than planned";
const NO_ROOT_COLUMN: &str = "it panics on a key that reads no column";
const SMALL_INTEGERS: &str = "of small integers it gives `Int32` where Polars plans their dtype";
const DECIMAL_MEAN: &str = "of a `Decimal` it gives the `Decimal` where Polars plans `Float64`";

/// The entries of which the sweep sets a form aside, each with why: what Polars gives of the form
/// is the same with every prefix run as with none, and holds no `Null` in place of the planned
/// dtype.
const SET_ASIDE: [(&str, &str); 46] = [
    ("Expr.add", ARITHMETIC_OF_NESTED),
    ("Expr.and_", BITS_OF_A_STRUCT),
    ("Expr.arr.head", CUT_OF_ARRAYS),
    ("Expr.arr.max", NOT_IMPLEMENTED),
    ("Expr.arr.mean", FLOAT_FOR_ANOTHER),
    ("Expr.arr.median", FLOAT_FOR_ANOTHER),
    ("Expr.arr.min", NOT_IMPLEMENTED),
    ("Expr.arr.slice", CUT_OF_ARRAYS),
    ("Expr.arr.std", FLOAT_FOR_ANOTHER),
    ("Expr.arr.tail", CUT_OF_ARRAYS),
    ("Expr.arr.var", FLOAT_FOR_ANOTHER),
    ("Expr.cat.ends_with", CAT_OF_ANOTHER),
    ("Expr.cat.len_bytes", CAT_OF_ANOTHER),
    ("Expr.cat.len_chars", CAT_OF_ANOTHER),
    ("Expr.cat.slice", CAT_OF_ANOTHER),
    ("Expr.cat.starts_with", CAT_OF_ANOTHER),
    ("Expr.cbrt", FLOAT_FOR_ANOTHER),
    ("Expr.ewm_mean", FLOAT_FOR_ANOTHER),
    ("Expr.ewm_std", FLOAT_FOR_ANOTHER),
    ("Expr.ewm_sum", FLOAT_FOR_ANOTHER),
    ("Expr.ewm_var", FLOAT_FOR_ANOTHER),
    ("Expr.fill_null", CATEGORIES_OF_A_VALUE),
    ("Expr.floordiv", ARITHMETIC_OF_NESTED),
    ("Expr.interpolate", NOT_IMPLEMENTED),
    ("Expr.list.concat", INNER_OF_A_LIST),
    ("Expr.list.mean", NOT_IMPLEMENTED),
    ("Expr.list.set_difference", NOT_IMPLEMENTED),
    ("Expr.list.set_intersection", NOT_IMPLEMENTED),
    ("Expr.list.set_symmetric_difference", NOT_IMPLEMENTED),
    ("Expr.list.set_union", NOT_IMPLEMENTED),
    ("Expr.list.std", FLOAT_FOR_ANOTHER),
    ("Expr.list.var", FLOAT_FOR_ANOTHER),
    ("Expr.mod", ARITHMETIC_OF_NESTED),
    ("Expr.mul", ARITHMETIC_OF_NESTED),
    ("Expr.or_", BITS_OF_A_STRUCT),
    ("Expr.replace_strict", SMALL_INTEGERS),
    ("Expr.sqrt", FLOAT_FOR_ANOTHER),
    ("Expr.sub", ARITHMETIC_OF_NESTED),
    ("Expr.truediv", FLOAT_FOR_ANOTHER),
    ("Expr.truncdiv", ARITHMETIC_OF_NESTED),
    ("Expr.xor", BITS_OF_A_STRUCT),
    ("polars.arg_sort_by", NO_ROOT_COLUMN),
    ("polars.coalesce", CATEGORIES_OF_A_VALUE),
    ("polars.concat_list", INNER_OF_A_LIST),
    ("polars.list", INNER_OF_A_LIST),
    ("polars.mean_horizontal", DECIMAL_MEAN),
];

/// What the sweep finds of an entry.
#[derive(Default)]
struct Swept {
    /// A call of it gave a dtype of the schema and one of the rows.
    asked: bool,
    /// Where a call of it lost the dtype on no prefix, or panicked.
    lost: Option<String>,
    /// A form of it gave the same with every prefix run as with none, and was set aside.
    set_aside: bool,
}

/// The document that selects `cumulative_eval(body)` of `column`, given `min_samples`.
fn selected(body: &Value, column: &str, min_samples: i64) -> String {
    let accumulated = call(
        "Expr.cumulative_eval",
        json!({ "expr": body, "min_samples": { "integer": min_samples } }),
    );
    document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression_from(column_call(column), vec![accumulated])]) }),
    )])
}

/// Whether the walk refuses `body` in that `select`, with four prefixes short of `min_samples`,
/// where Polars takes it: the walk reads the tables too.
fn walk_refuses(body: &Value, table: &DataFrame, column: &str) -> bool {
    let case = Case::of_document(
        &selected(body, column, 4),
        table.clone(),
        Connections::new(),
    );
    matches!(
        Question::any_refusal().judge(case).outcome(),
        Outcome::WalkRefusesOnly { .. }
    )
}

/// Whether the first call of `body` follows the element itself.
fn is_after_the_element(body: &Value) -> bool {
    body["expression"]["root"]["entry"] == "polars.element"
        && body["expression"]["methods"]
            .as_array()
            .is_some_and(|methods| methods.len() == 2)
}

/// The dtype of the schema and that of the rows of `cumulative_eval(body)` in a `select` of
/// `column`, given `min_samples`. `None` where Polars refuses the step, and `Err` with its words
/// where it panics.
fn dtypes_of(
    body: &Value,
    table: &DataFrame,
    column: &str,
    min_samples: i64,
) -> Result<Option<(DataType, DataType)>, String> {
    let text = selected(body, column, min_samples);
    let Ok(document) = Document::read(&text, TimeZonePolicy::Validate) else {
        return Ok(None);
    };
    // A panic of a thread of Polars here is no panic of what a judge asks beside it.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        panics::beside(|| {
            let given = &document.steps()[0];
            let tables = |_: &str| None;
            let connected = Connected::tables(&tables);
            let planned = ask::schema_of(given, 0, table, connected)?.ok()?;
            let rows = ask::collect(given, 0, table, connected, 10).ok()?;
            let planned = planned.iter().next().map(|(_, dtype)| dtype.clone())?;
            Some((planned, rows.columns().first()?.dtype().clone()))
        })
    }))
    .map_err(|payload| {
        let words = payload
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| payload.downcast_ref::<&str>().copied())
            .unwrap_or("a panic of no words");
        words.lines().next().unwrap_or_default().to_owned()
    })
}

/// The arguments of `entry` for a column: each setting of its options, a `Dtype` parameter given
/// each of [`CAST_TO`] too, each expression that it takes given the element and given a literal,
/// and each optional expression given the element.
fn arguments_of(entry: &'static dageist_catalog::Entry, column: &Column) -> Vec<Value> {
    let element = || expression_from(call("polars.element", json!({})), Vec::new());
    let Ok(settings) = axes::settings(entry, Some(column)) else {
        return Vec::new();
    };
    let mut found: Vec<Value> = settings
        .into_iter()
        .filter(|setting| setting.edge_group.is_none())
        .map(|setting| setting.arguments)
        .collect();
    let base = found.first().cloned().unwrap_or_else(|| json!({}));
    // A list of patterns is one literal for the whole column.
    let mut listed = serde_json::Map::new();
    for parameter in entry
        .parameters()
        .iter()
        .filter(|parameter| parameter.is_needed())
    {
        if let Ok(value) = axes::filler_of(entry, parameter, Some(column)) {
            listed.insert(parameter.name().to_owned(), value);
        }
    }
    // The fillers that Polars takes where those of the settings do not, and the forms written
    // where no filler serves, each also with each other parameter given.
    let mut bases = vec![Value::Object(listed)];
    bases.extend(written_arguments(entry.id().as_str(), column));
    // A selection of columns is none of the calls that the sweep can ask, whatever it is given.
    if !NOT_SWEPT.iter().any(|(id, _)| *id == entry.id().as_str()) {
        for given in bases.clone() {
            bases.extend(with_each_other(entry, &given, column));
        }
    }
    found.extend(bases);
    for parameter in entry.parameters() {
        if parameter.body().is_some() {
            continue;
        }
        match parameter.kind() {
            dageist_catalog::Kind::Dtype => {
                for dtype in CAST_TO {
                    let mut given = base.clone();
                    given[parameter.name()] = doc::dtype(dtype);
                    found.push(given);
                }
            }
            dageist_catalog::Kind::Expression(_) if !parameter.is_needed() => {
                let literal = axes::companion(Some(column)).expression(None);
                for held in [element(), literal] {
                    let mut given = base.clone();
                    given[parameter.name()] = if parameter.shape() == dageist_catalog::Shape::Many {
                        many(vec![held])
                    } else {
                        held
                    };
                    found.push(given);
                }
            }
            _ => {}
        }
    }
    // A parameter given in the place of another stands alone, as `strategy` of `fill_null` does.
    for given in &mut found {
        let Some(object) = given.as_object_mut() else {
            continue;
        };
        for parameter in entry.parameters() {
            if let Some(other) = parameter.in_place_of()
                && object.contains_key(parameter.name())
            {
                object.remove(other);
            }
        }
    }
    let of_the_element: Vec<Value> = found
        .iter()
        .filter_map(|given| {
            let mut given = given.clone();
            let mut replaced = false;
            for parameter in entry.parameters() {
                let takes_an_expression =
                    matches!(parameter.kind(), dageist_catalog::Kind::Expression(_))
                        && parameter.body().is_none()
                        && !parameter.role().is_a_count()
                        && parameter.role() != dageist_catalog::Role::Share
                        && parameter.name() != "offset";
                if takes_an_expression && given.get(parameter.name()).is_some() {
                    given[parameter.name()] = if parameter.shape() == dageist_catalog::Shape::Many {
                        many(vec![element()])
                    } else {
                        element()
                    };
                    replaced = true;
                }
            }
            replaced.then_some(given)
        })
        .collect();
    found.extend(of_the_element);
    found.extend(second_numbers(entry, &base, column));
    found
}

/// The numbers that a parameter is given beside 1, which the fillers give: Polars takes another
/// path for some calls by the value of a number, as `gather_every` of 1 is taken out. Each is
/// small, as is `len()` of the three rows of a table, so no call makes more than a few values for
/// a row; a negative number that a count cannot hold is refused by the builder or by a strict
/// cast. The guards of the asker stay on.
const SECOND_NUMBERS: [i64; 3] = [2, 0, -1];

/// `base` with each parameter that takes a number, or a value of any kind, given each of
/// [`SECOND_NUMBERS`], and each that takes an expression given `len()` too, a value of the prefix.
/// `other` of a set operation: on lists of temporal values or Booleans Polars refuses such a value
/// or gives a list of another dtype on no prefix; the second numbers are asked only on lists of
/// numbers.
fn second_numbers(
    entry: &'static dageist_catalog::Entry,
    base: &Value,
    column: &Column,
) -> Vec<Value> {
    let numbers = matches!(&column.dtype, DataType::List(inner) if inner.is_primitive_numeric());
    let of_no_numbers = entry.id().as_str().starts_with("Expr.list.set_") && !numbers;
    let mut found = Vec::new();
    for parameter in entry.parameters() {
        if parameter.body().is_some() || of_no_numbers {
            continue;
        }
        let values: Vec<Value> = match parameter.kind() {
            dageist_catalog::Kind::Value(
                dageist_catalog::ValueType::Integer
                | dageist_catalog::ValueType::Any
                | dageist_catalog::ValueType::AnyOrList,
            ) => SECOND_NUMBERS.into_iter().map(doc::integer).collect(),
            dageist_catalog::Kind::Value(dageist_catalog::ValueType::Float) => SECOND_NUMBERS
                .into_iter()
                .map(|number| json!({ "float": number as f64 }))
                .collect(),
            dageist_catalog::Kind::Expression(_) => SECOND_NUMBERS
                .into_iter()
                .map(integer_literal)
                .chain([expression_from(call("polars.len", json!({})), Vec::new())])
                .collect(),
            _ => continue,
        };
        for value in values {
            let mut given = base.clone();
            if let Some(object) = given.as_object_mut() {
                if let Some(other) = parameter.in_place_of() {
                    object.remove(other);
                }
                let value = if parameter.shape() == dageist_catalog::Shape::Many {
                    many(vec![value])
                } else {
                    value
                };
                object.insert(parameter.name().to_owned(), value);
            }
            found.push(given);
        }
    }
    found
}

/// `base` with each parameter that is no body given in turn: each option of a Boolean or a
/// choice, and what the filler gives each other one.
fn with_each_other(
    entry: &'static dageist_catalog::Entry,
    base: &Value,
    column: &Column,
) -> Vec<Value> {
    let mut found = Vec::new();
    for parameter in entry.parameters() {
        if parameter.body().is_some() {
            continue;
        }
        let one = parameter.shape() == dageist_catalog::Shape::One;
        let values = match parameter.kind() {
            dageist_catalog::Kind::Boolean if one => {
                vec![doc::boolean(true), doc::boolean(false)]
            }
            dageist_catalog::Kind::Choice(words) if one => {
                words.iter().map(|word| doc::choice(word)).collect()
            }
            _ => axes::filler_of(entry, parameter, Some(column))
                .into_iter()
                .collect(),
        };
        for value in values {
            let mut given = base.clone();
            if let Some(object) = given.as_object_mut() {
                if let Some(other) = parameter.in_place_of() {
                    object.remove(other);
                }
                object.insert(parameter.name().to_owned(), value);
                found.push(given);
            }
        }
    }
    found
}

/// Arguments written for the entries whose parameters the fillers give no value that Polars
/// takes, and for the parameters that only some of their forms take.
fn written_arguments(id: &str, column: &Column) -> Vec<Value> {
    let literal =
        |value: Value| expression_from(call("polars.lit", json!({ "value": value })), Vec::new());
    let text = |value: &str| literal(json!({ "string": value }));
    let date = |day: i64| {
        expression_from(
            call(
                "polars.lit",
                json!({ "value": { "integer": day }, "dtype": doc::dtype("Date") }),
            ),
            Vec::new(),
        )
    };
    let strings = |values: &[&str]| json!({ "list": values.iter().map(|value| json!({ "string": value })).collect::<Vec<_>>() });
    let numbers = |values: &[i64]| json!({ "list": values.iter().map(|value| json!({ "integer": value })).collect::<Vec<_>>() });
    let element = || expression_from(call("polars.element", json!({})), Vec::new());
    // Monday to Friday, so that the mask holds each option.
    let week = || {
        many(
            [true, true, true, true, true, false, false]
                .map(doc::boolean)
                .to_vec(),
        )
    };
    let binary = expression_from(
        text("a")["expression"]["root"].clone(),
        vec![call("Expr.cast", json!({ "dtype": doc::dtype("Binary") }))],
    );
    let constraints = doc::named(vec![(
        column.name.as_str(),
        literal(json!({ "boolean": null })),
    )]);
    let mut forms = vec![match id {
        // With no item the call gives a struct of no value: an item that aggregates, of the field
        // `x` of the structs of the world, is one that can lose the dtype.
        "Expr.struct.eval" | "Expr.struct.with_fields" => {
            json!({ "exprs": many(vec![doc::then(field_x(), [call("Expr.sum", json!({}))])]) })
        }
        "Expr.arr.join" | "Expr.list.join" => json!({ "separator": text(",") }),
        "Expr.bin_intervals" => {
            json!({ "intervals": numbers(&[1]), "labels": strings(&["a", "b"]) })
        }
        "Expr.bin_quantiles" => json!({
            "quantiles": { "list": [{ "float": 0.5 }] },
            "labels": strings(&["a", "b"]),
        }),
        "Expr.bin_ranks" => json!({
            "ranks": { "list": [{ "float": 0.5 }] },
            "labels": strings(&["a", "b"]),
        }),
        "Expr.dt.offset_by" => json!({ "by": text("1d") }),
        "Expr.dt.round" | "Expr.dt.truncate" => json!({ "every": text("1d") }),
        "Expr.str.json_path_match" => json!({ "json_path": { "string": "$.a" } }),
        "Expr.struct.rename_fields" => json!({ "names": strings(&["p", "q"]) }),
        "polars.date_range"
        | "polars.date_ranges"
        | "polars.datetime_range"
        | "polars.datetime_ranges" => {
            json!({ "start": date(0), "end": date(1), "interval": { "duration": "1d" } })
        }
        "polars.time_range" | "polars.time_ranges" => {
            json!({ "interval": { "duration": "12h" } })
        }
        "Expr.arr.to_struct" => json!({ "fields": strings(&["p", "q"]) }),
        "Expr.bin.find_many" => json!({ "patterns": many(vec![binary]) }),
        "Expr.bin.reinterpret" => json!({ "dtype": doc::dtype("Int8") }),
        "Expr.over" => json!({ "partition_by": many(vec![element()]) }),
        "Expr.filter" | "polars.when" => json!({ "constraints": constraints }),
        "polars.format" => json!({
            "f_string": { "string": "{}" },
            "args": many(vec![expression_from(
                call("polars.element", json!({})),
                Vec::new(),
            )]),
        }),
        "polars.nth" => json!({ "indices": numbers(&[0]) }),
        "polars.business_day_count" => json!({
            "start": date(0),
            "end": date(1),
            "week_mask": week(),
            "holidays": expression_from(
                call(
                    "polars.lit",
                    json!({
                        "value": { "list": [{ "integer": 0 }] },
                        "dtype": doc::dtype("List(Date)"),
                    }),
                ),
                Vec::new(),
            ),
        }),
        "Expr.dt.add_business_days" => {
            json!({ "n": literal(json!({ "integer": 1 })), "week_mask": week() })
        }
        "Expr.dt.is_business_day" => json!({ "week_mask": week() }),
        // A year that each time unit holds.
        "polars.datetime" => json!({
            "year": literal(json!({ "integer": 2000 })),
            "month": literal(json!({ "integer": 1 })),
            "day": literal(json!({ "integer": 1 })),
        }),
        "polars.struct" => json!({
            "exprs": many(vec![element()]),
            "named_exprs": doc::named(vec![("b", element())]),
        }),
        // A limit stands with a strategy that has a direction.
        "Expr.fill_null" => {
            json!({ "strategy": { "choice": "forward" }, "limit": { "integer": 1 } })
        }
        _ => return Vec::new(),
    }];
    // A count of bins, which Polars takes another way than a list of breakpoints.
    if id == "Expr.bin_intervals" {
        forms.push(json!({
            "intervals": { "integer": 2 },
            "labels": strings(&["a", "b"]),
        }));
    }
    forms
}

/// The bodies that hold each call of a condition, which `last` ends.
fn condition_bodies(column: &str) -> Vec<(Vec<&'static str>, Value)> {
    let element = || expression_from(call("polars.element", json!({})), Vec::new());
    let test = |method: &str| {
        expression_from(
            call("polars.element", json!({})),
            vec![call(method, json!({}))],
        )
    };
    let when = |method: &str| {
        call(
            "polars.when",
            json!({ "predicates": many(vec![test(method)]) }),
        )
    };
    let then = |entry: &str| call(entry, json!({ "statement": element() }));
    let chained =
        |entry: &str, method: &str| call(entry, json!({ "predicates": many(vec![test(method)]) }));
    let body = |methods: Vec<Value>| {
        let mut methods = methods;
        methods.push(call("Expr.last", json!({})));
        expression_from(when("Expr.is_not_null"), methods)
    };
    // A constraint compares a column, the value of the row in a body.
    let constraints = || {
        let nothing = expression_from(
            call("polars.lit", json!({ "value": { "boolean": null } })),
            Vec::new(),
        );
        doc::named(vec![(column, nothing)])
    };
    let constrained = |entry: &str| call(entry, json!({ "constraints": constraints() }));
    let of_constraints = expression_from(
        constrained("polars.when"),
        vec![
            then("When.then"),
            constrained("Then.when"),
            then("ChainedWhen.then"),
            constrained("ChainedThen.when"),
            then("ChainedWhen.then"),
            call("Expr.last", json!({})),
        ],
    );
    vec![
        (
            vec!["polars.when", "Then.when", "ChainedThen.when"],
            of_constraints,
        ),
        (
            vec!["polars.when", "When.then"],
            body(vec![then("When.then")]),
        ),
        (
            vec!["Then.otherwise"],
            body(vec![then("When.then"), then("Then.otherwise")]),
        ),
        (
            vec!["Then.when", "ChainedWhen.then", "ChainedThen.otherwise"],
            body(vec![
                then("When.then"),
                chained("Then.when", "Expr.is_null"),
                then("ChainedWhen.then"),
                then("ChainedThen.otherwise"),
            ]),
        ),
        (
            vec!["ChainedThen.when"],
            body(vec![
                then("When.then"),
                chained("Then.when", "Expr.is_null"),
                then("ChainedWhen.then"),
                chained("ChainedThen.when", "Expr.is_not_null"),
                then("ChainedWhen.then"),
            ]),
        ),
    ]
}

/// Whether `ran` holds `Null` values where `planned` holds none, at any depth: a group takes such
/// a column with no error.
fn holds_null_in_place(planned: &DataType, ran: &DataType) -> bool {
    fn holds_null(dtype: &DataType) -> bool {
        match dtype {
            DataType::Null => true,
            DataType::List(inner) | DataType::Array(inner, _) => holds_null(inner),
            DataType::Struct(fields) => fields.iter().any(|field| holds_null(field.dtype())),
            _ => false,
        }
    }
    holds_null(ran) && !holds_null(planned)
}

/// Asks Polars of `body` on the column `column` of nulls alone, with `min_samples` above its rows,
/// so that Polars runs the body on no prefix, and records what it gives for each of `entries`.
///
/// A form is set aside, as no loss of the selection, only where the run of every prefix gives the
/// same: the same dtype, which holds no `Null` in place of the planned one, or a panic of the same
/// words. An entry that is set aside stands in [`SET_ASIDE`] with why.
fn sweep(
    swept: &mut BTreeMap<&'static str, Swept>,
    entries: &[&'static str],
    body: &Value,
    table: &DataFrame,
    column: &Column,
) -> bool {
    let answer = dtypes_of(body, table, &column.name, 4);
    let lost = match answer {
        Ok(None) => return false,
        Ok(Some((planned, ran))) if planned == ran => None,
        Ok(Some((planned, ran))) => match dtypes_of(body, table, &column.name, 0) {
            Ok(Some((_, ran_each))) if ran_each == ran && !holds_null_in_place(&planned, &ran) => {
                set_aside(swept, entries);
                return true;
            }
            _ => Some(format!("{}: {planned} and {ran}", column.label)),
        },
        Err(words) => match dtypes_of(body, table, &column.name, 0) {
            Err(each) if each == words => {
                set_aside(swept, entries);
                return true;
            }
            _ => Some(format!("{}: {words}", column.label)),
        },
    };
    for entry in entries {
        let found = swept.entry(entry).or_default();
        found.asked = true;
        if found.lost.is_none() {
            found.lost.clone_from(&lost);
        }
    }
    true
}

/// An entry, a parameter of it and an option of the parameter, empty for any value.
type Given = (String, String, String);

/// Records each parameter that a call in `value` is given, with its option where it is a Boolean or
/// a choice.
fn record(given: &mut BTreeSet<Given>, value: &Value) {
    match value {
        Value::Object(map) => {
            let called = map.get("entry").and_then(Value::as_str);
            let arguments = map.get("arguments").and_then(Value::as_object);
            if let Some((entry, arguments)) = called.zip(arguments) {
                for (name, argument) in arguments {
                    given.insert((entry.to_owned(), name.clone(), String::new()));
                    // An argument of several values gives each of their options.
                    let held = argument.get("list").and_then(Value::as_array);
                    let each = held.map_or(std::slice::from_ref(argument), Vec::as_slice);
                    for value in each {
                        let option = value
                            .get("boolean")
                            .and_then(Value::as_bool)
                            .map(|held| held.to_string())
                            .or_else(|| {
                                value
                                    .get("choice")
                                    .and_then(Value::as_str)
                                    .map(str::to_owned)
                            });
                        if let Some(option) = option {
                            given.insert((entry.to_owned(), name.clone(), option));
                        }
                    }
                }
            }
            map.values().for_each(|held| record(given, held));
        }
        Value::Array(items) => items.iter().for_each(|held| record(given, held)),
        _ => {}
    }
}

/// Each parameter of `entry`, and each option of one that is a Boolean or a choice.
fn to_be_given(entry: &dageist_catalog::Entry) -> Vec<Given> {
    let mut found = Vec::new();
    for parameter in entry.parameters() {
        let options: Vec<&str> = match parameter.kind() {
            dageist_catalog::Kind::Boolean => vec!["", "true", "false"],
            dageist_catalog::Kind::Choice(words) => {
                std::iter::once("").chain(words.iter().copied()).collect()
            }
            _ => vec![""],
        };
        found.extend(options.into_iter().map(|option| {
            (
                entry.id().as_str().to_owned(),
                parameter.name().to_owned(),
                option.to_owned(),
            )
        }));
    }
    found
}

const EAGER: &str = "an expression of a step is never eager, and the builder refuses `eager`";
const OBJECTS: &str = "a step holds no object of Python, and the builder refuses `allow_object`";
const SCHEMA: &str =
    "a step does not cast a `Struct` to a schema, and the builder refuses `schema`";

/// The parameters and options of listed entries that no form that Polars evaluated is given, each
/// with why.
const NOT_GIVEN: [(&str, &str, &str, &str); 19] = [
    ("polars.coalesce", "eager", "true", EAGER),
    ("polars.corr", "eager", "true", EAGER),
    ("polars.cov", "eager", "true", EAGER),
    ("polars.date_range", "eager", "true", EAGER),
    ("polars.date_ranges", "eager", "true", EAGER),
    ("polars.datetime_range", "eager", "true", EAGER),
    ("polars.datetime_ranges", "eager", "true", EAGER),
    ("polars.int_range", "eager", "true", EAGER),
    ("polars.int_ranges", "eager", "true", EAGER),
    ("polars.linear_space", "eager", "true", EAGER),
    ("polars.linear_spaces", "eager", "true", EAGER),
    ("polars.lit", "allow_object", "true", OBJECTS),
    ("polars.ones", "eager", "true", EAGER),
    ("polars.repeat", "eager", "true", EAGER),
    ("polars.struct", "schema", "", SCHEMA),
    ("polars.struct", "eager", "true", EAGER),
    ("polars.time_range", "eager", "true", EAGER),
    ("polars.time_ranges", "eager", "true", EAGER),
    ("polars.zeros", "eager", "true", EAGER),
];

/// The entries of which the walk refuses a form: `fill_nan` by its parts, and `bin_intervals`
/// given a count and `fill_null` with `min`, `max` or `mean` for the path that Polars takes. A form
/// that it refuses says nothing of the entry.
const REFUSED_IN_A_FORM: [&str; 3] = ["Expr.bin_intervals", "Expr.fill_nan", "Expr.fill_null"];

/// Records that a form of each of `entries` was set aside.
fn set_aside(swept: &mut BTreeMap<&'static str, Swept>, entries: &[&'static str]) {
    for entry in entries {
        swept.entry(entry).or_default().set_aside = true;
    }
}

/// The list of the calls that keep the dtype of a body of `cumulative_eval` is what Polars says of
/// each method, function and condition of the catalogue: each call is asked in a `select` of a
/// column of nulls alone of each dtype of the world, with `min_samples` above the rows, so that
/// Polars runs the body on no prefix. An entry is on the list where every answer keeps the dtype
/// of the schema, and off it where one does not.
#[test]
fn the_calls_that_keep_the_dtype_of_a_body_are_those_that_polars_keeps_it_for() {
    let world = World::get();
    let labels: Vec<String> = world.columns("dtype").labels().map(str::to_owned).collect();
    let entries: Vec<&'static dageist_catalog::Entry> = dageist_catalog::entries()
        .iter()
        .filter(|entry| entry.applies().stands_in_an_expression())
        .collect();
    let of_label = |label: &String,
                    swept: &mut BTreeMap<&'static str, Swept>,
                    given_to: &mut BTreeSet<Given>| {
        let column = world.column(label);
        let mut table = world.of(&[label]);
        let nulls = Series::full_null(column.name.as_str().into(), table.height(), &column.dtype);
        table
            .with_column(nulls.into())
            .expect("the column of nulls");
        for entry in &entries {
            let id: &'static str = entry.id().as_str();
            // Polars ends the process on `arctan2` of a struct (a Polars bug candidate, #292).
            if id == "polars.arctan2" && matches!(column.dtype, DataType::Struct(..)) {
                continue;
            }
            for arguments in arguments_of(entry, column) {
                let body = match entry.applies() {
                    dageist_catalog::Applies::Expression => expression_from(
                        call("polars.element", json!({})),
                        vec![call(id, arguments.clone()), call("Expr.last", json!({}))],
                    ),
                    dageist_catalog::Applies::Function => expression_from(
                        call(id, arguments.clone()),
                        vec![call("Expr.last", json!({}))],
                    ),
                    _ => continue,
                };
                let mut ask = |body: &Value| {
                    let refused = REFUSED_IN_A_FORM.contains(&id)
                        && !dageist_catalog::keeps_its_dtype(
                            &read_as_a_body(body, &column.name),
                            &|_| false,
                        )
                        // A set operation given a number: Polars refuses it where it runs a
                        // prefix, and the walk by the tables.
                        || id.starts_with("Expr.list.set_")
                            && walk_refuses(body, &table, &column.name);
                    let evaluated = if refused {
                        let answer = dtypes_of(body, &table, &column.name, 4);
                        // A form refused for the path that Polars takes loses the dtype still,
                        // after the element of a column of nulls. A plan of `Null` has none to
                        // lose.
                        if matches!(id, "Expr.bin_intervals" | "Expr.fill_null")
                            && is_after_the_element(body)
                            && let Ok(Some((planned, ran))) = &answer
                            && *planned != DataType::Null
                        {
                            assert_ne!(planned, ran, "{id} of {}: {body}", column.label);
                        }
                        !matches!(answer, Ok(None))
                    } else {
                        sweep(swept, &[id], body, &table, column)
                    };
                    if evaluated {
                        record(given_to, body);
                    }
                };
                ask(&body);
                // A call that aggregates the values to lists first, after which Polars takes
                // another branch for a function that is not elementwise.
                if entry.applies() == dageist_catalog::Applies::Expression {
                    for first in ["Expr.reverse", "Expr.sort"] {
                        let body = expression_from(
                            call("polars.element", json!({})),
                            vec![
                                call(first, json!({})),
                                call(id, arguments.clone()),
                                call("Expr.last", json!({})),
                            ],
                        );
                        ask(&body);
                    }
                }
            }
            // `name.keep` needs the name of a column, which the element has none of.
            if id == "Expr.name.keep" {
                let body = expression_from(
                    column_call(&column.name),
                    vec![call(id, json!({})), call("Expr.last", json!({}))],
                );
                if sweep(swept, &[id], &body, &table, column) {
                    record(given_to, &body);
                }
            }
        }
        for (held, body) in condition_bodies(&column.name) {
            if sweep(swept, &held, &body, &table, column) {
                record(given_to, &body);
            }
        }
    };
    // The dtypes are asked on several threads, and what each thread finds is put together.
    let threads = std::thread::available_parallelism().map_or(1, |count| count.get().min(8));
    let found: Vec<(BTreeMap<&'static str, Swept>, BTreeSet<Given>)> =
        std::thread::scope(|scope| {
            (0..threads)
                .map(|first| {
                    let of_label = &of_label;
                    let labels = &labels;
                    scope.spawn(move || {
                        let mut swept = BTreeMap::new();
                        let mut given_to = BTreeSet::new();
                        for label in labels.iter().skip(first).step_by(threads) {
                            of_label(label, &mut swept, &mut given_to);
                        }
                        (swept, given_to)
                    })
                })
                .collect::<Vec<_>>()
                .into_iter()
                .map(|held| held.join().expect("a thread of the sweep"))
                .collect()
        });
    let mut swept: BTreeMap<&'static str, Swept> = BTreeMap::new();
    let mut given_to = BTreeSet::new();
    for (of_a_thread, given) in found {
        given_to.extend(given);
        for (id, held) in of_a_thread {
            let into = swept.entry(id).or_default();
            into.asked |= held.asked;
            into.set_aside |= held.set_aside;
            into.lost = into.lost.take().or(held.lost);
        }
    }
    let listed: BTreeSet<&str> = dageist_catalog::CALLS_THAT_KEEP_A_DTYPE
        .iter()
        .copied()
        .collect();
    let kept: BTreeSet<&str> = swept
        .iter()
        .filter(|(_, found)| found.asked && found.lost.is_none())
        .map(|(id, _)| *id)
        .collect();
    let wrong: Vec<String> = listed
        .difference(&kept)
        .map(|id| {
            let why = swept
                .get(id)
                .and_then(|found| found.lost.clone())
                .unwrap_or_else(|| "not asked".to_owned());
            format!("on the list: {id}: {why}")
        })
        .chain(
            kept.difference(&listed)
                .map(|id| format!("off the list, and keeps it: {id}")),
        )
        .collect();
    let set_aside: Vec<&str> = swept
        .iter()
        .filter(|(_, found)| found.set_aside)
        .map(|(id, _)| *id)
        .collect();
    let recorded: Vec<&str> = SET_ASIDE.iter().map(|(id, _)| *id).collect();
    assert_eq!(set_aside, recorded, "{wrong:#?}");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    let not_given: Vec<Given> = entries
        .iter()
        .filter(|entry| listed.contains(entry.id().as_str()))
        .flat_map(|entry| to_be_given(entry))
        .filter(|held| !given_to.contains(held))
        .collect();
    let recorded: Vec<Given> = NOT_GIVEN
        .iter()
        .map(|(entry, parameter, option, _)| {
            (
                (*entry).to_owned(),
                (*parameter).to_owned(),
                (*option).to_owned(),
            )
        })
        .collect();
    assert_eq!(not_given, recorded);
    let not_asked: Vec<&str> = entries
        .iter()
        .map(|entry| entry.id().as_str())
        .filter(|id| !swept.get(id).is_some_and(|found| found.asked))
        .collect();
    let recorded: Vec<&str> = NOT_SWEPT.iter().map(|(id, _)| *id).collect();
    let mut not_asked = not_asked;
    not_asked.sort_unstable();
    assert_eq!(not_asked, recorded);
}

/// The body of `cumulative_eval` that `body` writes, as the catalogue reads it.
fn read_as_a_body(body: &Value, column: &str) -> Expression {
    let accumulated = call("Expr.cumulative_eval", json!({ "expr": body }));
    let text = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression_from(column_call(column), vec![accumulated])]) }),
    )]);
    let document = Document::read(&text, TimeZonePolicy::Validate).expect("a document");
    let Some(ArgumentValue::List(items)) = document.steps()[0].call().argument("exprs") else {
        panic!("the expressions of a select");
    };
    let Some(ArgumentValue::Expression(selected)) = items.first() else {
        panic!("one expression");
    };
    let accumulated = selected.methods().last().expect("cumulative_eval");
    let Some(ArgumentValue::Expression(body)) = accumulated.argument("expr") else {
        panic!("a body");
    };
    body.clone()
}

/// The text of a step that groups `column` and evaluates `cumulative_eval(body)` of it in each
/// group, which no test asks of Polars.
fn accumulated_in_a_group(body: &Value, column: &Column) -> String {
    let accumulated = call("Expr.cumulative_eval", json!({ "expr": body }));
    document(vec![doc::grouping(
        "s",
        json!({ "by": many(vec![doc::column("k")]) }),
        vec![call(
            "LazyGroupBy.agg",
            json!({ "aggs": many(vec![expression_from(column_call(&column.name), vec![accumulated])]) }),
        )],
    )])
}

/// The conditions and the `fill_nan`s of the elements of `column`, each with its parts: a value for
/// each element, an aggregation of the elements, `len()`, a column and a literal, in each place.
/// The second value says that Polars evaluates the condition as it is written: its predicate is no
/// literal and its values differ. It is not set for a chain, of which Polars takes the dtype from
/// the first value.
fn conditions_of_every_part(column: &Column) -> Vec<(Value, bool)> {
    let element = || call("polars.element", json!({}));
    let read = || column_call(&column.name);
    let of = |root: Value, methods: Vec<&str>| {
        expression_from(
            root,
            methods.iter().map(|name| call(name, json!({}))).collect(),
        )
    };
    let literal = |value: Value| call("polars.lit", json!({ "value": value }));
    let null = || of(literal(json!({ "boolean": null })), vec![]);
    let listed = || {
        of(
            literal(json!({ "list": [{ "integer": 1 }, { "integer": 2 }] })),
            vec![],
        )
    };
    // Calls of literals, and a call that Polars takes out, which the walk cannot tell, so that it
    // refuses them beside anything; a range over the prefix.
    let int_range = |end: Value, followed: Vec<Value>| {
        expression_from(call("polars.int_range", json!({ "end": end })), followed)
    };
    let length = || expression_from(call("polars.len", json!({})), Vec::new());
    let one = || literal(json!({ "integer": 1 }));
    let others = || {
        [
            expression_from(one(), vec![call("Expr.shift", json!({}))]),
            expression_from(
                one(),
                vec![call("Expr.get", json!({ "index": integer_literal(0) }))],
            ),
            int_range(integer_literal(3), vec![call("Expr.sum", json!({}))]),
            of(
                call(
                    "polars.corr",
                    json!({
                        "a": of(literal(json!({ "float": 1.0 })), vec![]),
                        "b": of(literal(json!({ "float": 2.0 })), vec![]),
                    }),
                ),
                vec![],
            ),
            expression_from(
                element(),
                vec![
                    call("Expr.max", json!({})),
                    call("Expr.gather_every", json!({ "n": { "integer": 1 } })),
                ],
            ),
        ]
    };
    // A nested condition of each kind: values of the elements, one value of the prefix, literals
    // and parts of two kinds. The walk tells the first two.
    let nested = |predicate: Value, statement: Value, other: Value| {
        expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![predicate]) }),
            ),
            vec![
                call("When.then", json!({ "statement": statement })),
                call("Then.otherwise", json!({ "statement": other })),
            ],
        )
    };
    let elements = || of(element(), vec![]);
    let test = |method: &str| of(element(), vec![method]);
    let told_conditions = || {
        [
            nested(test("Expr.is_null"), elements(), elements()),
            nested(test("Expr.has_nulls"), test("Expr.max"), test("Expr.min")),
        ]
    };
    let untold_conditions = || {
        [
            nested(
                of(literal(json!({ "boolean": true })), vec![]),
                of(one(), vec![]),
                of(literal(json!({ "integer": 2 })), vec![]),
            ),
            nested(test("Expr.is_null"), test("Expr.max"), elements()),
        ]
    };
    // An aggregation after a call whose number of values the data decide.
    let summed = || of(element(), vec!["Expr.drop_nulls", "Expr.sum"]);
    // Each value, with whether the walk tells what it gives.
    let values = || {
        let told = [
            of(element(), vec![]),
            of(element(), vec!["Expr.max"]),
            of(call("polars.len", json!({})), vec![]),
            of(read(), vec![]),
            null(),
            listed(),
            int_range(length(), vec![]),
            summed(),
        ];
        let untold = others().into_iter().chain(untold_conditions());
        told.into_iter()
            .chain(told_conditions())
            .map(|value| (value, true))
            .chain(untold.map(|value| (value, false)))
            .collect::<Vec<_>>()
    };
    let above_none = || {
        expression_from(
            call("polars.len", json!({})),
            vec![call("Expr.gt", json!({ "other": integer_literal(0) }))],
        )
    };
    let predicates = || {
        [
            (of(element(), vec!["Expr.is_null"]), true),
            (of(element(), vec!["Expr.has_nulls"]), true),
            (above_none(), true),
            (of(read(), vec!["Expr.is_null"]), true),
            (of(literal(json!({ "boolean": true })), vec![]), false),
        ]
    };
    let when = |predicate: &Value| {
        call(
            "polars.when",
            json!({ "predicates": many(vec![predicate.clone()]) }),
        )
    };
    let then = |entry: &str, value: &Value| call(entry, json!({ "statement": value }));
    let last = || call("Expr.last", json!({}));
    let mut found = Vec::new();
    for (predicate, evaluated) in predicates() {
        for (statement, told) in values() {
            // With no `otherwise`, the condition ends the body, so it is one value only where
            // each part is.
            found.push((
                expression_from(when(&predicate), vec![then("When.then", &statement)]),
                false,
            ));
            for (other, other_told) in values() {
                let same = other == statement;
                found.push((
                    expression_from(
                        when(&predicate),
                        vec![
                            then("When.then", &statement),
                            then("Then.otherwise", &other),
                            last(),
                        ],
                    ),
                    evaluated && !same && told && other_told,
                ));
            }
        }
    }
    // A constraint compares a column, which is one value for each prefix. A grid holds no cell of
    // it beside an aggregation that a group evaluates, so the forms stand here in a `select`.
    let constrained = call(
        "polars.when",
        json!({ "constraints": doc::named(vec![(column.name.as_str(), null())]) }),
    );
    for (statement, _) in values() {
        for (other, _) in values() {
            found.push((
                expression_from(
                    constrained.clone(),
                    vec![
                        then("When.then", &statement),
                        then("Then.otherwise", &other),
                        last(),
                    ],
                ),
                false,
            ));
        }
    }
    // The second predicate and value of a chain.
    let first = of(element(), vec!["Expr.is_null"]);
    let held = of(element(), vec![]);
    for (predicate, _) in predicates() {
        for (statement, _) in values() {
            found.push((
                expression_from(
                    when(&first),
                    vec![
                        then("When.then", &held),
                        call(
                            "Then.when",
                            json!({ "predicates": many(vec![predicate.clone()]) }),
                        ),
                        then("ChainedWhen.then", &statement),
                        then("ChainedThen.otherwise", &held),
                        last(),
                    ],
                ),
                // A chain is a condition beside another, whose dtype Polars takes from the first
                // value: the walk judges every part, which is stricter.
                false,
            ));
        }
    }
    if column.dtype == DataType::Float64 {
        let parts = || {
            [
                (element(), vec![]),
                (element(), vec!["Expr.first"]),
                (call("polars.len", json!({})), vec![]),
                (read(), vec![]),
                (literal(json!({ "float": 1.0 })), vec![]),
            ]
        };
        let followed = parts()
            .map(|(root, methods)| (of(root, methods), true))
            .into_iter()
            .chain(others().into_iter().map(|part| (part, false)));
        for (followed, told) in followed {
            for (other, after) in parts() {
                let value = of(other, after);
                let differ = value != followed;
                let mut chain = followed.clone();
                if let Some(methods) = chain["expression"]["methods"].as_array_mut() {
                    methods.push(call("Expr.fill_nan", json!({ "value": value })));
                    methods.push(last());
                }
                found.push((chain, differ && told));
            }
        }
    }
    found
}

/// The walk keeps a condition or a `fill_nan` in a body of `cumulative_eval` where Polars keeps its
/// dtype on no prefix: where no part of it is one value for each prefix beside one that is a value
/// for each element. Each form is asked in a `select` of a column of nulls alone, with
/// `min_samples` above its rows. No form that the walk keeps loses the dtype, and a form that the
/// walk refuses and that Polars evaluates as written loses it.
#[test]
fn a_condition_and_fill_nan_keep_the_dtype_where_their_parts_are_of_one_kind() {
    let world = World::get();
    let mut lost_and_kept = Vec::new();
    let mut refused_and_not_lost = Vec::new();
    let mut lost_and_asked = Vec::new();
    let mut lost = 0;
    let mut kept = 0;
    for label in ["Int64", "Float64", "String", "List(Int64)"] {
        let column = world.column(label);
        let mut table = world.of(&[label]);
        let nulls = Series::full_null(column.name.as_str().into(), table.height(), &column.dtype);
        table
            .with_column(nulls.into())
            .expect("the column of nulls");
        for (body, loses_where_refused) in conditions_of_every_part(column) {
            let read = read_as_a_body(&body, &column.name);
            let keeps = dageist_catalog::keeps_its_dtype(&read, &|_| false);
            let loses = match dtypes_of(&body, &table, &column.name, 4) {
                Ok(None) => continue,
                Ok(Some((planned, ran))) => planned != ran,
                Err(_) => true,
            };
            lost += usize::from(loses);
            kept += usize::from(!loses);
            if loses && keeps {
                lost_and_kept.push(format!("{label}: {body}"));
            }
            // The guard of the harness holds each such form that a group evaluates.
            if loses && !constant_body::is_in_a_group(&accumulated_in_a_group(&body, column)) {
                lost_and_asked.push(format!("{label}: {body}"));
            }
            if !loses && !keeps && loses_where_refused {
                refused_and_not_lost.push(format!("{label}: {body}"));
            }
        }
    }
    assert!(lost_and_kept.is_empty(), "{lost_and_kept:#?}");
    assert!(refused_and_not_lost.is_empty(), "{refused_and_not_lost:#?}");
    assert!(lost_and_asked.is_empty(), "{lost_and_asked:#?}");
    assert!(lost > 100 && kept > 100, "{lost} lost, {kept} kept");
}

/// The entries that no form of the sweep of the parts below reaches, each with why. A new entry
/// that no form reaches fails that test until it stands here.
const NOT_REACHED_AS_A_PART: [(&str, &str); 0] = [];

/// The receivers that the sweep of the parts gives each entry: a value for each element, the same
/// reversed, so that a group holds a list, a number of values that the data decide, one value of
/// the prefix, a column and a literal.
fn receivers_of_a_part(column: &Column) -> Vec<(&'static str, Value)> {
    let element = |methods: &[&str]| {
        expression_from(
            call("polars.element", json!({})),
            methods.iter().map(|name| call(name, json!({}))).collect(),
        )
    };
    vec![
        ("the element", element(&[])),
        ("the element reversed", element(&["Expr.reverse"])),
        (
            "the element without its nulls",
            element(&["Expr.drop_nulls"]),
        ),
        ("an aggregation of the element", element(&["Expr.first"])),
        (
            "a column",
            expression_from(column_call(&column.name), Vec::new()),
        ),
        (
            "a literal",
            axes::companion_of_element(Some(column)).expression(None),
        ),
    ]
}

/// What `entry` given `arguments` gives of `receiver`: the call after it, or for a function the
/// call with each expression that it takes given `receiver`.
fn applied(
    entry: &'static dageist_catalog::Entry,
    arguments: &Value,
    receiver: &Value,
) -> Option<Value> {
    let id = entry.id().as_str();
    match entry.applies() {
        dageist_catalog::Applies::Expression => {
            let mut given = receiver.clone();
            given["expression"]["methods"]
                .as_array_mut()?
                .push(call(id, arguments.clone()));
            Some(given)
        }
        dageist_catalog::Applies::Function => {
            let mut arguments = arguments.clone();
            for parameter in entry.parameters() {
                let takes_an_expression =
                    matches!(parameter.kind(), dageist_catalog::Kind::Expression(_))
                        && !parameter.role().is_a_count()
                        && parameter.role() != dageist_catalog::Role::Share;
                if takes_an_expression && arguments.get(parameter.name()).is_some() {
                    arguments[parameter.name()] =
                        if parameter.shape() == dageist_catalog::Shape::Many {
                            many(vec![receiver.clone()])
                        } else {
                            receiver.clone()
                        };
                }
            }
            Some(expression_from(call(id, arguments), Vec::new()))
        }
        _ => None,
    }
}

/// The conditions that hold `part`: in the predicate and as the value, each beside the elements
/// and beside an aggregation of them.
fn conditions_around(part: &Value) -> Vec<Value> {
    let element = |methods: Vec<Value>| expression_from(call("polars.element", json!({})), methods);
    // `null` in `json!` is the JSON value, so the literal takes another name.
    let nothing = expression_from(
        call("polars.lit", json!({ "value": { "boolean": null } })),
        Vec::new(),
    );
    let condition = |predicate: Value, value: Value| {
        expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![predicate]) }),
            ),
            vec![
                call("When.then", json!({ "statement": value })),
                call("Then.otherwise", json!({ "statement": nothing })),
                call("Expr.last", json!({})),
            ],
        )
    };
    let mut read = part.clone();
    if let Some(methods) = read["expression"]["methods"].as_array_mut() {
        methods.push(call("Expr.is_null", json!({})));
    }
    let test = |method: &str| element(vec![call(method, json!({}))]);
    vec![
        condition(read.clone(), element(Vec::new())),
        condition(read, test("Expr.first")),
        condition(test("Expr.is_null"), part.clone()),
        condition(test("Expr.has_nulls"), part.clone()),
    ]
}

/// The calls of `fill_nan` that hold `part`, on floats: the elements and an aggregation of them
/// filled by it, and it filled by them.
fn fills_around(part: &Value) -> Vec<Value> {
    let element = |methods: Vec<Value>| expression_from(call("polars.element", json!({})), methods);
    let first = || element(vec![call("Expr.first", json!({}))]);
    let filled = |mut followed: Value, value: Value| {
        if let Some(methods) = followed["expression"]["methods"].as_array_mut() {
            methods.push(call("Expr.fill_nan", json!({ "value": value })));
            methods.push(call("Expr.last", json!({})));
        }
        followed
    };
    vec![
        filled(element(Vec::new()), part.clone()),
        filled(first(), part.clone()),
        filled(part.clone(), element(Vec::new())),
        filled(part.clone(), first()),
    ]
}

/// Whether Polars loses the dtype of `body` on no prefix: `None` where it refuses it, and not
/// where every prefix run gives the same, which is no loss of the selection.
fn loses_its_dtype(body: &Value, table: &DataFrame, column: &str) -> Option<bool> {
    Some(match dtypes_of(body, table, column, 4) {
        Ok(None) => return None,
        Ok(Some((planned, ran))) if planned == ran => false,
        Ok(Some((planned, ran))) => !matches!(
            dtypes_of(body, table, column, 0),
            Ok(Some((_, each))) if each == ran && !holds_null_in_place(&planned, &ran)
        ),
        Err(words) => !matches!(dtypes_of(body, table, column, 0), Err(each) if each == words),
    })
}

/// No body of `cumulative_eval` that the walk keeps loses its dtype where Polars runs it on no
/// prefix, of the bodies that hold a call of the list as a part of a condition or of `fill_nan`,
/// after each receiver. Each entry of the list is reached by a form that Polars takes, on one
/// dtype at least. Each body is asked in a `select`.
#[test]
fn no_body_that_the_walk_keeps_loses_its_dtype_with_a_listed_call_as_a_part() {
    let world = World::get();
    let preferred = [
        "Int64",
        "Float64",
        "String",
        "Boolean",
        "List(Int64)",
        "Datetime(us)",
    ];
    let labels: Vec<String> = world.columns("dtype").labels().map(str::to_owned).collect();
    let tables: Vec<(&Column, DataFrame)> = preferred
        .iter()
        .copied()
        .map(str::to_owned)
        .chain(
            labels
                .into_iter()
                .filter(|label| !preferred.contains(&label.as_str())),
        )
        .map(|label| {
            let column = world.column(&label);
            let mut table = world.of(&[&label]);
            let nulls =
                Series::full_null(column.name.as_str().into(), table.height(), &column.dtype);
            table
                .with_column(nulls.into())
                .expect("the column of nulls");
            (column, table)
        })
        .collect();
    let entries: Vec<&'static dageist_catalog::Entry> = dageist_catalog::CALLS_THAT_KEEP_A_DTYPE
        .iter()
        .map(|id| dageist_catalog::entry(id).expect("an entry"))
        .filter(|entry| {
            matches!(
                entry.applies(),
                dageist_catalog::Applies::Expression | dageist_catalog::Applies::Function
            )
        })
        .collect();
    let float_at = tables
        .iter()
        .position(|(column, _)| column.dtype == DataType::Float64);
    assert!(float_at.is_some(), "a column of floats");
    // Each setting of the arguments of `entry` after one receiver, in the bodies that `around`
    // builds, on the first dtype that Polars takes the first of them on. `elements` gives the
    // place of the table that the bodies of a column's setting run on.
    let ask_after = |entry: &'static dageist_catalog::Entry,
                     receiver: usize,
                     around: fn(&Value) -> Vec<Value>,
                     elements: &dyn Fn(usize) -> Option<usize>,
                     lost: &mut Vec<String>| {
        let mut reached = false;
        let mut settings = 0;
        loop {
            let mut more = false;
            for (at, (column, _)) in tables.iter().enumerate() {
                // `arctan2` of a struct ends the process (a Polars bug candidate, #292).
                if entry.id().as_str() == "polars.arctan2"
                    && matches!(column.dtype, DataType::Struct(..))
                {
                    continue;
                }
                let Some(on) = elements(at) else {
                    continue;
                };
                let arguments = arguments_of(entry, column);
                let Some(given) = arguments.get(settings) else {
                    continue;
                };
                more = true;
                let (label, held) = receivers_of_a_part(column).swap_remove(receiver);
                let Some(part) = applied(entry, given, &held) else {
                    continue;
                };
                let (body_column, table) = &tables[on];
                let bodies = around(&part);
                if loses_its_dtype(&bodies[0], table, &body_column.name).is_none() {
                    continue;
                }
                reached = true;
                for body in bodies {
                    let read = read_as_a_body(&body, &body_column.name);
                    if dageist_catalog::keeps_its_dtype(&read, &|_| false)
                        && loses_its_dtype(&body, table, &body_column.name) == Some(true)
                    {
                        lost.push(format!(
                            "{} of {label} on {}: {body}",
                            entry.id().as_str(),
                            column.label
                        ));
                    }
                }
                break;
            }
            if !more {
                return reached;
            }
            settings += 1;
        }
    };
    let asked = |entry: &'static dageist_catalog::Entry| {
        let mut lost = Vec::new();
        let mut reached = false;
        for (receiver, (label, _)) in receivers_of_a_part(tables[0].0).iter().enumerate() {
            reached |= ask_after(
                entry,
                receiver,
                conditions_around,
                &|at| Some(at),
                &mut lost,
            );
            // `fill_nan` follows floats. A literal stands beside them whatever its dtype.
            let literal = *label == "a literal";
            reached |= ask_after(
                entry,
                receiver,
                fills_around,
                &|at| float_at.filter(|float| literal || at == *float),
                &mut lost,
            );
        }
        (lost, reached)
    };
    let threads = std::thread::available_parallelism().map_or(1, |count| count.get().min(8));
    let found: Vec<(&str, Vec<String>, bool)> = std::thread::scope(|scope| {
        (0..threads)
            .map(|first| {
                let asked = &asked;
                let entries = &entries;
                scope.spawn(move || {
                    entries
                        .iter()
                        .skip(first)
                        .step_by(threads)
                        .map(|entry| {
                            let (lost, reached) = asked(entry);
                            (entry.id().as_str(), lost, reached)
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
            .flat_map(|held| held.join().expect("a thread of the sweep"))
            .collect()
    });
    let lost: Vec<&String> = found.iter().flat_map(|(_, lost, _)| lost).collect();
    assert!(lost.is_empty(), "{} lost:\n{lost:#?}", lost.len());
    let mut unreached: Vec<&str> = found
        .iter()
        .filter(|(_, _, reached)| !reached)
        .map(|(id, _, _)| *id)
        .collect();
    unreached.sort_unstable();
    let recorded: Vec<&str> = NOT_REACHED_AS_A_PART.iter().map(|(id, _)| *id).collect();
    assert_eq!(unreached, recorded);
}

/// The forms that Polars rewrites by the value of an argument, on both sides of the value: a
/// comparison of `len()` or `null_count` with 0 or 1, which it replaces by a literal, `is_empty`
/// or `has_nulls`; a condition that it replaces by a sum, which `count` compared with 0 makes; `eq`
/// and `ne` of `true` or `false`, which it replaces by the value or its negation; `and_` of `false`
/// and `or_` of `true` after a scalar, which it replaces by a literal; a condition whose predicate
/// is a literal, which it replaces by a branch; and `then(true).otherwise(false)`, which it
/// replaces by `fill_null`. No body that the walk keeps of them loses its dtype, as the body itself
/// or as a part of a condition, also with a call after the form.
#[test]
fn the_forms_that_polars_rewrites_by_a_value_keep_the_dtype_where_the_walk_keeps_them() {
    let world = World::get();
    let element = |methods: Vec<Value>| expression_from(call("polars.element", json!({})), methods);
    let literal =
        |value: Value| expression_from(call("polars.lit", json!({ "value": value })), Vec::new());
    let plain = |name: &str| call(name, json!({}));
    let compared = |name: &str, other: i64| call(name, json!({ "other": integer_literal(other) }));
    let mut lost = Vec::new();
    let mut kept = 0;
    for label in ["Int64", "Boolean"] {
        let column = world.column(label);
        let mut table = world.of(&[label]);
        let nulls = Series::full_null(column.name.as_str().into(), table.height(), &column.dtype);
        table
            .with_column(nulls.into())
            .expect("the column of nulls");
        let mut forms = Vec::new();
        for count in ["Expr.count", "Expr.len", "Expr.null_count"] {
            for comparison in [
                "Expr.eq", "Expr.ne", "Expr.lt", "Expr.le", "Expr.gt", "Expr.ge",
            ] {
                for other in [0, 1, 2] {
                    forms.push(element(vec![plain(count), compared(comparison, other)]));
                }
            }
        }
        for other in [0, 1] {
            forms.push(expression_from(
                call(
                    "polars.when",
                    json!({ "predicates": many(vec![element(vec![
                        plain("Expr.count"),
                        compared("Expr.gt", other),
                    ])]) }),
                ),
                vec![
                    call(
                        "When.then",
                        json!({ "statement": element(vec![plain("Expr.sum")]) }),
                    ),
                    call(
                        "Then.otherwise",
                        json!({ "statement": literal(json!({ "boolean": null })) }),
                    ),
                ],
            ));
        }
        let boolean = |value: bool| literal(json!({ "boolean": value }));
        let branches = |predicate: Value, statement: Value, other: Value| {
            expression_from(
                call(
                    "polars.when",
                    json!({ "predicates": many(vec![predicate]) }),
                ),
                vec![
                    call("When.then", json!({ "statement": statement })),
                    call("Then.otherwise", json!({ "statement": other })),
                ],
            )
        };
        for value in [true, false] {
            forms.push(branches(
                boolean(value),
                element(Vec::new()),
                element(Vec::new()),
            ));
            forms.push(branches(
                boolean(value),
                element(vec![plain("Expr.max")]),
                element(vec![plain("Expr.min")]),
            ));
        }
        for predicate in ["Expr.is_null", "Expr.has_nulls"] {
            forms.push(branches(
                element(vec![plain(predicate)]),
                boolean(true),
                boolean(false),
            ));
        }
        if column.dtype == DataType::Boolean {
            for value in [true, false] {
                let others = || json!({ "others": many(vec![boolean(value)]) });
                for name in ["Expr.and_", "Expr.or_"] {
                    forms.push(element(vec![call(name, others())]));
                    forms.push(element(vec![plain("Expr.max"), call(name, others())]));
                }
                for name in ["Expr.eq", "Expr.ne"] {
                    let other = json!({ "other": boolean(value) });
                    forms.push(element(vec![call(name, other)]));
                }
            }
        }
        for form in forms {
            for after in [
                None,
                Some(call("Expr.shift", json!({ "n": integer_literal(0) }))),
            ] {
                let mut part = form.clone();
                if let (Some(after), Some(methods)) =
                    (&after, part["expression"]["methods"].as_array_mut())
                {
                    methods.push(after.clone());
                }
                let mut bodies = conditions_around(&part);
                let mut ended = part.clone();
                if let Some(methods) = ended["expression"]["methods"].as_array_mut() {
                    methods.push(plain("Expr.last"));
                }
                bodies.push(ended);
                for body in bodies {
                    let read = read_as_a_body(&body, &column.name);
                    if !dageist_catalog::keeps_its_dtype(&read, &|_| false) {
                        continue;
                    }
                    match loses_its_dtype(&body, &table, &column.name) {
                        Some(true) => lost.push(format!("{label}: {body}")),
                        Some(false) => kept += 1,
                        None => {}
                    }
                }
            }
        }
    }
    assert!(lost.is_empty(), "{lost:#?}");
    assert!(kept > 300, "{kept} kept and asked");
}

/// A table of three rows: `k` of two keys, `n` of integers and `s`, a struct of `x`, an `Int64`,
/// and `y`, a string.
fn structs_of_three_rows() -> DataFrame {
    let fields = df!("x" => [5_i64, 3, 1], "y" => ["p", "q", "r"]).expect("a table");
    let mut table = df!("k" => [1_i64, 1, 2], "n" => [10_i64, 20, 30]).expect("a table");
    table
        .with_column(fields.into_struct("s".into()).into_series().into())
        .expect("a column of three rows");
    table
}

/// A column of `Int64` of the world, as which the fillers read the field `x`.
fn integers_of_the_world() -> Column {
    World::get().column("Int64").clone()
}

fn field_x() -> Value {
    expression_from(
        call(
            "polars.field",
            json!({ "name": { "list": [{ "field": "x" }] } }),
        ),
        Vec::new(),
    )
}

/// The column of the world that the calls of `entry` are asked of: the field `x` of the struct
/// holds its values.
fn column_of_an_entry(entry: &str) -> &'static str {
    const OF: [(&str, &str); 10] = [
        ("Expr.str.", "String"),
        ("Expr.dt.total_", "Duration(us)"),
        ("Expr.dt.add_business_days", "Date"),
        ("Expr.dt.is_business_day", "Date"),
        ("Expr.dt.", "Datetime(us, UTC)"),
        ("Expr.list.", "List(Int64)"),
        ("Expr.arr.", "Array(Int64, 2)"),
        ("Expr.bin.", "Binary"),
        ("Expr.cat.", "Categorical"),
        ("Expr.struct.", "Struct(x: Int64, y: String)"),
    ];
    OF.iter()
        .find(|(prefix, _)| entry.starts_with(prefix))
        .map_or("Int64", |(_, column)| column)
}

/// The three rows of [`structs_of_three_rows`] with the values of the column `label` of the world
/// as the field `x`, and that column beside the struct.
fn structs_of(label: &str) -> DataFrame {
    let world = World::get();
    let column = world.column(label);
    let values = world.of(&[label]);
    let values = values
        .column(&column.name)
        .expect("the column of the world")
        .clone();
    let mut table = structs_of_three_rows();
    let strings = df!("y" => ["p", "q", "r"]).expect("a table");
    let fields = DataFrame::new(
        3,
        vec![
            values.clone().with_name("x".into()),
            strings.column("y").expect("the strings").clone(),
        ],
    )
    .expect("two fields of three values");
    table
        .with_column(fields.into_struct("s".into()).into_series().into())
        .expect("a column of three rows");
    table.with_column(values).expect("a column of three rows");
    table
}

/// The items of the catalogue: each function at each setting of its options, and each method after
/// `field("x")` at each setting, of the dtype that [`column_of_an_entry`] gives it. Each expression
/// that a call takes, an optional one too, is given as the setting gives it, as a literal and as a
/// field. A body is as the setting gives it. Each item is asked as it is and followed by `first`,
/// which leaves one value of what a window or another call gives of each row. The second list
/// names the entries of which no setting is made.
fn items_of_each_call() -> (Vec<(String, Value)>, Vec<String>) {
    let mut items = Vec::new();
    let mut unasked = Vec::new();
    for entry in dageist_catalog::entries() {
        let function = entry.applies() == dageist_catalog::Applies::Function;
        if !function && entry.applies() != dageist_catalog::Applies::Expression {
            continue;
        }
        let column = World::get()
            .column(column_of_an_entry(entry.id().as_str()))
            .clone();
        let Ok(settings) = axes::settings(entry, Some(&column)) else {
            unasked.push(entry.id().as_str().to_owned());
            continue;
        };
        let mut given = BTreeSet::new();
        for setting in settings
            .into_iter()
            .filter(|setting| setting.edge_group.is_none())
        {
            for operand in [None, Some(integer_literal(2)), Some(field_x())] {
                let mut arguments = setting.arguments.clone();
                if let Some(operand) = &operand {
                    for parameter in entry.parameters() {
                        if !matches!(parameter.kind(), dageist_catalog::Kind::Expression(_))
                            || parameter.body().is_some()
                        {
                            continue;
                        }
                        arguments[parameter.name()] =
                            if parameter.shape() == dageist_catalog::Shape::Many {
                                many(vec![operand.clone()])
                            } else {
                                operand.clone()
                            };
                    }
                }
                let made = call(entry.id().as_str(), arguments);
                let item = if function {
                    expression_from(made, Vec::new())
                } else {
                    doc::then(field_x(), [made])
                };
                for item in [
                    item.clone(),
                    doc::then(item, [call("Expr.first", json!({}))]),
                ] {
                    if given.insert(item.to_string()) {
                        items.push((entry.id().as_str().to_owned(), item));
                    }
                }
            }
        }
    }
    (items, unasked)
}

/// The two entries of struct bodies.
const STRUCT_BODIES: [&str; 2] = ["Expr.struct.eval", "Expr.struct.with_fields"];

/// `receiver.struct.eval(q=item)`, or `with_fields` of it.
fn item_beside(body: &str, receiver: &Value, item: &Value) -> Value {
    doc::then(
        receiver.clone(),
        [call(body, json!({ "exprs": many(vec![item.clone()]) }))],
    )
}

/// A struct of the literal `value` as `x`, which Polars holds as a literal.
fn literal_struct_of(value: i64) -> Value {
    expression_from(
        call(
            "polars.struct",
            json!({ "exprs": many(vec![doc::then(
                integer_literal(value),
                [call("Expr.alias", json!({ "name": { "string": "x" } }))],
            )]) }),
        ),
        Vec::new(),
    )
}

/// The structs that have not one value for each row: the first, a head of two and a literal.
fn structs_of_other_values() -> [(&'static str, Value); 3] {
    let after = |method: Value| doc::then(doc::column("s"), [method]);
    [
        ("the first", after(call("Expr.first", json!({})))),
        (
            "the head of two",
            after(call("Expr.head", json!({ "n": integer_literal(2) }))),
        ),
        ("a literal struct", literal_struct_of(5)),
    ]
}

/// What `engine` gives of the one step of `text` on `table`.
fn given_by(engine: Engine, text: &str, table: &DataFrame) -> Result<DataFrame, String> {
    let document =
        Document::read(text, TimeZonePolicy::Validate).map_err(|refusal| format!("{refusal:?}"))?;
    let step = &document.steps()[0];
    let on_k = keys_of_a_pivot().lazy();
    let tables = |name: &str| (name == "on_k").then(|| on_k.clone());
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        panics::beside(|| ask::collect_on(engine, step, 0, table, Connected::tables(&tables), 10))
    }))
    .unwrap_or_else(|_| Err("a panic".to_owned()))
}

/// The values that a `pivot` of `k` makes columns of.
fn keys_of_a_pivot() -> DataFrame {
    df!("k" => [1_i64, 2]).expect("the values")
}

const ENGINES: [Engine; 2] = [Engine::InMemory, Engine::Streaming];

/// What the walk and Polars say of the step of `text` on `table`, and what each engine gives of it.
fn in_each_engine(text: &str, table: &DataFrame) -> (Outcome, Vec<Result<DataFrame, String>>) {
    let case = Case::of_document(text, table.clone(), Connections::new());
    let outcome = Question::any_refusal().judge(case).outcome().clone();
    let given = ENGINES
        .into_iter()
        .map(|engine| given_by(engine, text, table))
        .collect();
    (outcome, given)
}

/// What the walk refuses the step of `text` on `table` with, where it refuses it, and `None` where
/// a guard of the harness holds the step back, which no run asks then.
fn walk_refusal(text: &str, table: &DataFrame) -> Option<Option<RefusalSource>> {
    let connections = Connections::new().table("on_k", keys_of_a_pivot());
    Case::of_document(text, table.clone(), connections)
        .ok()
        .map(|case| case.refused_by())
}

/// What a recorded reason writes for a form that a guard of the harness holds back.
const HELD_BACK: &str = "held back";

/// The name of what refuses a form, as the recorded reasons write it.
fn name_of(refusal: RefusalSource) -> &'static str {
    match refusal {
        RefusalSource::Rule(rule) => rule.name(),
        RefusalSource::Polars(_) => "the tables",
        RefusalSource::Structure => "the structure",
    }
}

/// The entries of `asked` that are in no form of `kept`, by what refuses their forms.
fn never_kept(
    asked: &BTreeMap<String, BTreeSet<&'static str>>,
    kept: &BTreeSet<String>,
) -> BTreeMap<String, BTreeSet<String>> {
    let mut by_refusals: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (entry, refusals) in asked {
        if !kept.contains(entry) {
            let refusals: Vec<&str> = refusals.iter().copied().collect();
            by_refusals
                .entry(refusals.join(", "))
                .or_default()
                .insert(entry.clone());
        }
    }
    by_refusals
}

/// The recorded `lines` of the entries that the walk keeps in no form, as [`never_kept`] gives
/// them.
fn recorded_never_kept(lines: &[(&str, &[&str])]) -> BTreeMap<String, BTreeSet<String>> {
    lines
        .iter()
        .map(|(why, entries)| {
            let entries = entries.iter().map(|entry| (*entry).to_owned()).collect();
            ((*why).to_owned(), entries)
        })
        .collect()
}

/// The calls whose values no test compares, each with why two runs of one form can differ. Each
/// test still holds that both engines succeed or both fail, with one schema and one height.
const NOT_COMPARED: [(&str, &str); 13] = [
    (
        "Expr.bottom_k",
        "Polars keeps no order of the values that `bottom_k` gives",
    ),
    ("Expr.bottom_k_by", "of tied keys Polars keeps no order"),
    ("Expr.max_by", "of tied keys Polars keeps no order"),
    ("Expr.min_by", "of tied keys Polars keeps no order"),
    (
        "Expr.top_k",
        "Polars keeps no order of the values that `top_k` gives",
    ),
    ("Expr.top_k_by", "of tied keys Polars keeps no order"),
    (
        "Expr.dt.second",
        "the engines compute the fraction of a second in another order, so the last bits differ",
    ),
    (
        "Expr.list.sample",
        "no seed is set, so each run draws again",
    ),
    ("Expr.mode", "of several modes, Polars keeps no order"),
    ("Expr.sample", "no seed is set, so each run draws again"),
    ("Expr.shuffle", "no seed is set, so each run draws again"),
    (
        "Expr.unique",
        "Polars keeps no order of the values that `unique` gives",
    ),
    (
        "Expr.value_counts",
        "Polars keeps no order of the values that `value_counts` counts",
    ),
];

/// The calls of which no test compares anything that two runs give, each with why.
const NOT_COMPARED_AT_ALL: [(&str, &str); 1] = [(
    "Expr.str.replace_all",
    "Polars refuses a null value to put in place, outside a struct body too, and whether an \
     engine meets one depends on the count of threads (#292)",
)];

/// What a test compares of what two runs of a form of one entry give.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Compared {
    /// The values, the schema and the height.
    Values,
    /// The schema and the height: [`NOT_COMPARED`].
    Shape,
    /// Nothing: [`NOT_COMPARED_AT_ALL`].
    Nothing,
}

fn compared_of(entry: &str) -> Compared {
    let records = |lines: &[(&str, &str)]| lines.iter().any(|(recorded, _)| *recorded == entry);
    if records(&NOT_COMPARED_AT_ALL) {
        Compared::Nothing
    } else if records(&NOT_COMPARED) {
        Compared::Shape
    } else {
        Compared::Values
    }
}

/// Whether the two runs of `given` give the same, as far as `compared` says.
fn give_the_same(compared: Compared, given: &[Result<DataFrame, String>]) -> bool {
    match (compared, given) {
        (Compared::Nothing, _) => true,
        (Compared::Values, [Ok(one), Ok(other)]) => one.equals_missing(other),
        (Compared::Shape, [Ok(one), Ok(other)]) => {
            one.schema() == other.schema() && one.height() == other.height()
        }
        // A panic is no error that two runs share.
        (_, [Err(one), Err(other)]) => one != "a panic" && other != "a panic",
        _ => false,
    }
}

/// Whether both runs of `given` panic.
fn panic_in_both(given: &[Result<DataFrame, String>]) -> bool {
    matches!(given, [Err(one), Err(other)] if one == "a panic" && other == "a panic")
}

/// The calls of the catalogue that the walk keeps in an item beside a struct that has not one value
/// for each row, and of which the engines give different values, each with why the difference is no
/// matter of the rows.
const DIFFERS_BESIDE_OTHER_VALUES: [(&str, &str); 2] = [
    (
        "Expr.diff",
        "the in-memory engine of a debug build overflows where `diff` drops more values than it \
         has, outside a struct body too, and the release gives a null (#292)",
    ),
    (
        "Expr.rle",
        "the streaming engine panics on `rle` that `first` follows, outside a struct body too \
         (#292)",
    ),
];

/// The entries of which a kept form panics in both engines, each with why.
const PANICS_BESIDE_OTHER_VALUES: [(&str, &str); 9] = [
    (
        "Expr.arr.head",
        "`as_array=True` of a column that holds a null array panics, outside a struct body too, a Polars \
         bug candidate (#292)",
    ),
    (
        "Expr.arr.slice",
        "`as_array=True` of a column that holds a null array panics, outside a struct body too, a Polars \
         bug candidate (#292)",
    ),
    (
        "Expr.arr.tail",
        "`as_array=True` of a column that holds a null array panics, outside a struct body too, a Polars \
         bug candidate (#292)",
    ),
    (
        "Expr.cat.ends_with",
        "the walk tells no dtype of a field of a literal number, so the rule \
         `cat-method-takes-categories` is not applied, as after `struct.field` outside a struct body, \
         and Polars panics (#459)",
    ),
    (
        "Expr.cat.len_bytes",
        "the walk tells no dtype of a field of a literal number, so the rule \
         `cat-method-takes-categories` is not applied, as after `struct.field` outside a struct body, \
         and Polars panics (#459)",
    ),
    (
        "Expr.cat.len_chars",
        "the walk tells no dtype of a field of a literal number, so the rule \
         `cat-method-takes-categories` is not applied, as after `struct.field` outside a struct body, \
         and Polars panics (#459)",
    ),
    (
        "Expr.cat.slice",
        "the walk tells no dtype of a field of a literal number, so the rule \
         `cat-method-takes-categories` is not applied, as after `struct.field` outside a struct body, \
         and Polars panics (#459)",
    ),
    (
        "Expr.cat.starts_with",
        "the walk tells no dtype of a field of a literal number, so the rule \
         `cat-method-takes-categories` is not applied, as after `struct.field` outside a struct body, \
         and Polars panics (#459)",
    ),
    (
        "Expr.diff",
        "a debug build overflows where `diff` drops more values than it has, outside a struct body too, \
         and the release gives a null (#292)",
    ),
];

/// The entries of which the walk keeps no form beside such a struct, by what refuses their forms:
/// rules, `the tables` or `the structure`, `Polars` where the walk and Polars refuse a form
/// together, and `held back` where a guard of the harness does.
const NEVER_KEPT_BESIDE_OTHER_VALUES: [(&str, &[&str]); 12] = [
    (
        "Polars, field-names-fit-the-struct, held back",
        &["Expr.struct.rename_fields"],
    ),
    (
        "Polars, held back, holidays-are-a-list-of-dates, the tables",
        &["polars.business_day_count"],
    ),
    ("Polars, strptime-dtype-is-a-time", &["Expr.str.strptime"]),
    (
        "Polars, the tables",
        &[
            "Expr.arr.join",
            "Expr.bin.find_many",
            "Expr.bin.reinterpret",
            "Expr.list.join",
            "Expr.name.prefix_fields",
            "Expr.name.suffix_fields",
            "Expr.str.contains_any",
            "Expr.str.extract_many",
            "Expr.str.find_many",
            "Expr.str.replace_many",
        ],
    ),
    ("arg-sort-by-names-its-first-key", &["polars.arg_sort_by"]),
    (
        "bin-labels-are-one-for-each-bin",
        &["Expr.bin_intervals", "Expr.bin_quantiles", "Expr.bin_ranks"],
    ),
    ("element-only-in-a-body", &["polars.element"]),
    ("exclude-follows-a-selection", &["Expr.exclude"]),
    ("held back", &["Expr.rolling"]),
    (
        "held back, the tables",
        &[
            "polars.date_range",
            "polars.date_ranges",
            "polars.datetime_range",
            "polars.datetime_ranges",
        ],
    ),
    ("name-keep-needs-a-column", &["Expr.name.keep"]),
    (
        "struct-body-meets-the-rows",
        &[
            "Expr.over",
            "polars.all",
            "polars.col",
            "polars.exclude",
            "polars.first",
            "polars.last",
            "polars.len",
            "polars.nth",
            "polars.row_index",
        ],
    ),
];

/// The rule `struct-body-meets-the-rows` refuses an item that reads the rows beside a struct that
/// may not have one value for each row. Each function, and each method after a field, stands here
/// as an item of both struct bodies beside the first struct of a column, a head of two and a
/// literal struct: where the walk keeps it, the in-memory engine and the streaming engine give the
/// same. Each entry has a form that the walk keeps, or a recorded reason.
#[test]
fn each_item_that_the_walk_keeps_beside_a_struct_of_other_values_is_the_same_in_each_engine() {
    let (items, unasked) = items_of_each_call();
    assert_eq!(unasked, Vec::<String>::new());
    let mut differs = BTreeSet::new();
    let mut panics = BTreeSet::new();
    let mut asked: BTreeMap<String, BTreeSet<&'static str>> = BTreeMap::new();
    let mut kept = BTreeSet::new();
    for (entry, item) in items {
        let table = structs_of(column_of_an_entry(&entry));
        let refusals = asked.entry(entry.clone()).or_default();
        for (receiver, held) in structs_of_other_values() {
            for body in STRUCT_BODIES {
                let text = document(vec![step(
                    "s",
                    "LazyFrame.select",
                    json!({ "exprs": many(vec![item_beside(body, &held, &item)]) }),
                )]);
                match walk_refusal(&text, &table) {
                    Some(None) => {}
                    Some(Some(refusal)) => {
                        refusals.insert(name_of(refusal));
                        continue;
                    }
                    None => {
                        refusals.insert(HELD_BACK);
                        continue;
                    }
                }
                let (outcome, given) = in_each_engine(&text, &table);
                if outcome != Outcome::BothAllow {
                    refusals.insert("Polars");
                    continue;
                }
                kept.insert(entry.clone());
                if panic_in_both(&given) {
                    println!("a panic in both engines, {receiver} {entry}: {text}");
                    panics.insert(entry.clone());
                } else if !give_the_same(compared_of(&entry), &given) {
                    println!("{receiver} {entry}: {text}\n{given:?}");
                    differs.insert(entry.clone());
                }
            }
        }
    }
    let recorded: BTreeSet<String> = DIFFERS_BESIDE_OTHER_VALUES
        .iter()
        .map(|(entry, _)| (*entry).to_owned())
        .collect();
    assert_eq!(differs, recorded);
    let recorded: BTreeSet<String> = PANICS_BESIDE_OTHER_VALUES
        .iter()
        .map(|(entry, _)| (*entry).to_owned())
        .collect();
    assert_eq!(panics, recorded);
    // An entry that no kept form compares is recorded for nothing.
    for (entry, _) in NOT_COMPARED.iter().chain(&NOT_COMPARED_AT_ALL) {
        assert!(kept.contains(*entry), "{entry} is compared in no form");
    }
    assert_eq!(
        never_kept(&asked, &kept),
        recorded_never_kept(&NEVER_KEPT_BESIDE_OTHER_VALUES)
    );
}

/// Whether `aggregated`, what `agg` by `k` gives of `held`, holds for each group what `held`
/// gives of the rows of that group alone, in `select`. Where `select` refuses the rows, nothing is
/// compared.
fn gives_what_each_group_gives(
    engine: Engine,
    compared: Compared,
    held: &Value,
    aggregated: &DataFrame,
    table: &DataFrame,
) -> bool {
    let text = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![held.clone()]) }),
    )]);
    [1_i64, 2].into_iter().all(|key| {
        let of_the_group = |frame: &DataFrame| {
            frame
                .clone()
                .lazy()
                .filter(col("k").eq(lit(key)))
                .collect()
                .expect("the rows of one key")
        };
        let Ok(expected) = given_by(engine, &text, &of_the_group(table)) else {
            return true;
        };
        let got = of_the_group(aggregated);
        // A selection of no column gives the key alone.
        let (Some(got), Some(expected)) = (got.columns().get(1), expected.columns().first()) else {
            return got.width() == expected.width() + 1;
        };
        let got = got.as_materialized_series();
        let expected = expected.as_materialized_series();
        // A value for each row of the group is gathered as one list, and one value is not.
        let values = match got.dtype() {
            DataType::List(inner) if **inner == *expected.dtype() => got
                .explode(ExplodeOptions {
                    empty_as_null: false,
                    keep_nulls: true,
                })
                .expect("the values of one group"),
            _ => got.clone(),
        };
        let mut values = values;
        values.rename(expected.name().clone());
        match compared {
            Compared::Values => values.equals_missing(expected),
            Compared::Shape => values.dtype() == expected.dtype() && values.len() == expected.len(),
            Compared::Nothing => true,
        }
    })
}

/// `item` with the column `column` of the table in place of each field that it reads.
fn without_fields(item: &Value, column: &str) -> Value {
    match item {
        Value::Object(entries) => {
            if entries.get("entry").and_then(Value::as_str) == Some("polars.field") {
                return call("polars.col", json!({ "name": { "columns": [column] } }));
            }
            Value::Object(
                entries
                    .iter()
                    .map(|(name, value)| (name.clone(), without_fields(value, column)))
                    .collect(),
            )
        }
        Value::Array(values) => Value::Array(
            values
                .iter()
                .map(|value| without_fields(value, column))
                .collect(),
        ),
        _ => item.clone(),
    }
}

/// The document that evaluates `bare`, a form without a struct body, in `context`, where the walk
/// keeps it and no guard of the harness holds it back, and `None` otherwise. No run asks a form of
/// which neither has seen.
fn bare_form(context: &str, bare: Value, table: &DataFrame) -> Option<String> {
    let text = document(vec![step_of_a_context(context, bare)]);
    matches!(walk_refusal(&text, table), Some(None)).then_some(text)
}

/// Whether the document `text` gives over no row another dtype than over rows.
fn loses_its_dtype_over_no_row(engine: Engine, text: &str, table: &DataFrame) -> bool {
    let Ok(rows) = given_by(engine, text, table) else {
        return false;
    };
    matches!(
        given_by(engine, text, &table.clear()),
        Ok(out) if out.dtypes() != rows.dtypes()
    )
}

/// What the runs of the forms in a group found.
#[derive(Default)]
struct InGroups {
    /// What refuses the forms of each entry.
    asked: BTreeMap<String, BTreeSet<&'static str>>,
    /// The entries of which a form ran.
    kept: BTreeSet<String>,
    /// The forms that lose their dtype over no group, or panic, and whose bare form does not.
    failed: Vec<String>,
    /// The entries of which `agg` gives other values than `select` of each group.
    differs: BTreeSet<String>,
    /// The entries of which a form loses its dtype as its bare form does.
    lost_outside: BTreeSet<String>,
    /// The entries of which a form panics as its bare form does.
    panics_outside: BTreeSet<String>,
    /// The entries of which the walk or a guard holds back the bare form of a form that failed.
    bare_held_back: BTreeSet<String>,
    /// The entries of which a form panics as [`PANICS_THAT_NO_RULE_REFUSES`] records.
    unrefused: BTreeSet<String>,
}

impl InGroups {
    /// Runs `held`, a form of `entry`, in `agg` and in `rolling` of `table`, where the walk keeps
    /// it: over rows and over no row, and in `agg` against what `select` gives of each group.
    /// `bare` is the form without the struct body, which a failure of the call alone shows.
    fn ask(&mut self, entry: &str, held: &Value, bare: &Value, table: &DataFrame, nested: bool) {
        let empty = table.clear();
        self.asked.entry(entry.to_owned()).or_default();
        for context in ["agg", "rolling"] {
            let text = document(vec![step_of_a_context(context, held.clone())]);
            let refusal = match walk_refusal(&text, table) {
                Some(None) => None,
                Some(Some(refusal)) => Some(name_of(refusal)),
                None => Some(HELD_BACK),
            };
            if let Some(refusal) = refusal {
                self.refused(entry, refusal);
                continue;
            }
            for engine in ENGINES {
                match given_by(engine, &text, table) {
                    Ok(rows) => {
                        self.kept.insert(entry.to_owned());
                        if context == "agg"
                            && !gives_what_each_group_gives(
                                engine,
                                compared_of(entry),
                                held,
                                &rows,
                                table,
                            )
                        {
                            self.differs.insert(entry.to_owned());
                            println!("by group, {engine:?}: {text}");
                        }
                        let over_no_row = given_by(engine, &text, &empty);
                        let same = matches!(
                            &over_no_row,
                            Ok(out) if out.dtypes() == rows.dtypes()
                        );
                        // An engine that refuses the call of no row says so.
                        let refused = matches!(&over_no_row, Err(words) if words != "a panic");
                        if same || refused {
                            continue;
                        }
                        match bare_form(context, bare.clone(), table) {
                            Some(bare) if loses_its_dtype_over_no_row(engine, &bare, table) => {
                                self.lost_outside.insert(entry.to_owned());
                            }
                            Some(_) => self.failed.push(format!("{engine:?} {context}: {text}")),
                            None => {
                                self.bare_held_back.insert(entry.to_owned());
                            }
                        }
                    }
                    Err(words) if words == "a panic" && nested && panics_unrefused(entry) => {
                        self.unrefused.insert(entry.to_owned());
                    }
                    Err(words) if words == "a panic" => {
                        match bare_form(context, bare.clone(), table) {
                            Some(bare)
                                if given_by(engine, &bare, table) == Err("a panic".to_owned()) =>
                            {
                                self.panics_outside.insert(entry.to_owned());
                            }
                            Some(_) => self
                                .failed
                                .push(format!("a panic, {engine:?} {context}: {text}")),
                            None => {
                                self.bare_held_back.insert(entry.to_owned());
                            }
                        }
                    }
                    Err(_) => self.refused(entry, "Polars"),
                }
            }
        }
    }

    fn refused(&mut self, entry: &str, refusal: &'static str) {
        self.asked
            .entry(entry.to_owned())
            .or_default()
            .insert(refusal);
    }

    /// Holds what the runs found to what is recorded of them.
    fn assert_recorded(&self, recorded: &Recorded<'_>) {
        assert!(
            self.failed.is_empty(),
            "{} forms: {:#?}",
            self.failed.len(),
            self.failed
        );
        let entries = |lines: &[(&str, &str)]| -> BTreeSet<String> {
            lines.iter().map(|(entry, _)| (*entry).to_owned()).collect()
        };
        assert_eq!(self.lost_outside, entries(recorded.lost_outside));
        assert_eq!(self.panics_outside, entries(recorded.panics_outside));
        assert_eq!(self.differs, entries(recorded.differs));
        assert_eq!(self.bare_held_back, entries(recorded.bare_held_back));
        assert_eq!(self.unrefused, entries(recorded.unrefused));
        assert_eq!(
            never_kept(&self.asked, &self.kept),
            recorded_never_kept(recorded.never_kept)
        );
    }
}

/// What is recorded of the runs of forms in a group, each entry with why.
struct Recorded<'a> {
    lost_outside: &'a [(&'a str, &'a str)],
    panics_outside: &'a [(&'a str, &'a str)],
    differs: &'a [(&'a str, &'a str)],
    bare_held_back: &'a [(&'a str, &'a str)],
    unrefused: &'a [(&'a str, &'a str)],
    never_kept: &'a [(&'a str, &'a [&'a str])],
}

/// The entries that no run over no group asks, each with why.
const NOT_RUN_OVER_NO_GROUP: [(&str, &str); 1] = [(
    "Expr.cumulative_eval",
    "Polars computes it wrongly after a value of one for each group, so no test evaluates it in \
     a group",
)];

/// The calls that lose their dtype over no group in an item as they do outside a struct body, on a
/// column of the rows: the loss is no matter of the struct body.
const LOSES_WITHOUT_A_STRUCT_BODY: [(&str, &str); 2] = [
    ("Expr.gather", "`gather.rs` collects without a dtype (#886)"),
    (
        "Expr.rolling_rank",
        "`apply.rs` collects a call over no group without a dtype (#886)",
    ),
];

/// The calls that panic in an item as they do outside a struct body, on a column of the rows: each
/// with why. A case that the walk refuses is none of these.
const PANICS_WITHOUT_A_STRUCT_BODY: [(&str, &str); 3] = [
    (
        "Expr.arr.head",
        "`as_array=True` of a column that holds a null array, a Polars bug candidate (#292)",
    ),
    (
        "Expr.arr.slice",
        "`as_array=True` of a column that holds a null array, a Polars bug candidate (#292)",
    ),
    (
        "Expr.arr.tail",
        "`as_array=True` of a column that holds a null array, a Polars bug candidate (#292)",
    ),
];

/// The calls of which `agg` gives other values than `select` gives of the rows of each group, each
/// with why.
const DIFFERS_BY_GROUP: [(&str, &str); 0] = [];

/// The entries of which the walk keeps no form in a group, by what refuses their forms.
const NEVER_KEPT_IN_A_GROUP: [(&str, &[&str]); 30] = [
    (
        "Polars, duration-is-valid, literal-struct-in-a-group-takes-literals, struct-body-follows-no-field-of-one-value-in-a-group, struct-body-keeps-its-dtype-over-no-group, struct-of-one-value-takes-operators-in-a-group",
        &[
            "Expr.rolling_max_by",
            "Expr.rolling_mean_by",
            "Expr.rolling_median_by",
            "Expr.rolling_min_by",
            "Expr.rolling_quantile_by",
            "Expr.rolling_std_by",
            "Expr.rolling_sum_by",
            "Expr.rolling_var_by",
        ],
    ),
    (
        "Polars, duration-is-valid, literal-struct-in-a-group-takes-literals, struct-body-follows-no-field-of-one-value-in-a-group, struct-body-keeps-its-dtype-over-no-group, struct-of-one-value-takes-operators-in-a-group, the tables",
        &["Expr.rolling_rank_by"],
    ),
    (
        "Polars, literal-struct-in-a-group-takes-literals, struct-body-follows-no-field-of-one-value-in-a-group, struct-body-keeps-its-dtype-over-no-group, struct-of-one-value-takes-operators-in-a-group",
        &[
            "Expr.interpolate_by",
            "Expr.list.item",
            "Expr.list.to_array",
        ],
    ),
    (
        "Polars, literal-struct-in-a-group-takes-literals, struct-body-follows-no-field-of-one-value-in-a-group, struct-body-keeps-its-dtype-over-no-group, struct-of-one-value-takes-operators-in-a-group, the tables",
        &[
            "Expr.bin.find_many",
            "Expr.dt.offset_by",
            "Expr.dt.truncate",
            "Expr.str.contains_any",
            "Expr.str.extract_many",
            "Expr.str.find_many",
            "Expr.str.replace_many",
        ],
    ),
    (
        "Polars, struct-body-follows-no-field-of-one-value-in-a-group, struct-body-keeps-its-dtype-over-no-group, struct-body-meets-the-rows, values-meet-in-count",
        &["Expr.over"],
    ),
    (
        "append-without-upcast-meets-one-dtype, literal-struct-in-a-group-takes-literals, struct-body-follows-no-field-of-one-value-in-a-group, struct-body-keeps-its-dtype-over-no-group, struct-of-one-value-takes-operators-in-a-group, values-meet-in-count",
        &["Expr.append"],
    ),
    ("arg-sort-by-names-its-first-key", &["polars.arg_sort_by"]),
    (
        "bin-labels-are-one-for-each-bin",
        &["Expr.bin_intervals", "Expr.bin_quantiles", "Expr.bin_ranks"],
    ),
    (
        "duration-is-valid, literal-struct-in-a-group-takes-literals",
        &["Expr.dt.round"],
    ),
    ("element-only-in-a-body", &["polars.element"]),
    ("exclude-follows-a-selection", &["Expr.exclude"]),
    (
        "field-names-fit-the-struct, held back, literal-struct-in-a-group-takes-literals",
        &["Expr.struct.rename_fields"],
    ),
    (
        "format-places-are-the-arguments, literal-struct-in-a-group-takes-literals, struct-body-keeps-its-dtype-over-no-group, struct-of-one-value-takes-operators-in-a-group",
        &["polars.format"],
    ),
    ("held back", &["Expr.rolling"]),
    (
        "held back, holidays-are-a-list-of-dates, literal-struct-in-a-group-takes-literals, the tables",
        &["polars.business_day_count"],
    ),
    (
        "held back, literal-struct-in-a-group-takes-literals, parameter-takes-one-value, struct-body-follows-no-field-of-one-value-in-a-group, struct-body-keeps-its-dtype-over-no-group, struct-of-one-value-takes-operators-in-a-group, values-meet-in-count",
        &["Expr.extend_constant"],
    ),
    (
        "held back, literal-struct-in-a-group-takes-literals, parameter-takes-one-value, struct-body-keeps-its-dtype-over-no-group, struct-of-one-value-takes-operators-in-a-group, the tables, values-meet-in-count",
        &["polars.linear_space"],
    ),
    (
        "held back, literal-struct-in-a-group-takes-literals, parameter-takes-one-value, struct-body-keeps-its-dtype-over-no-group, struct-of-one-value-takes-operators-in-a-group, values-meet-in-count",
        &[
            "polars.int_range",
            "polars.ones",
            "polars.repeat",
            "polars.zeros",
        ],
    ),
    (
        "held back, literal-struct-in-a-group-takes-literals, sample-takes-n-or-a-fraction, struct-body-follows-no-field-of-one-value-in-a-group, struct-body-keeps-its-dtype-over-no-group, struct-of-one-value-takes-operators-in-a-group, values-meet-in-count",
        &["Expr.sample"],
    ),
    (
        "held back, the tables",
        &[
            "polars.date_range",
            "polars.date_ranges",
            "polars.datetime_range",
            "polars.datetime_ranges",
        ],
    ),
    (
        "is-in-takes-a-list, literal-struct-in-a-group-takes-literals",
        &["Expr.is_in"],
    ),
    (
        "json-path-is-valid, literal-struct-in-a-group-takes-literals",
        &["Expr.str.json_path_match"],
    ),
    (
        "literal-struct-in-a-group-takes-literals, parameter-takes-one-value, struct-body-follows-no-field-of-one-value-in-a-group, struct-body-keeps-its-dtype-over-no-group, struct-of-one-value-takes-operators-in-a-group, values-meet-in-count",
        &[
            "Expr.bottom_k",
            "Expr.bottom_k_by",
            "Expr.slice",
            "Expr.top_k",
            "Expr.top_k_by",
        ],
    ),
    (
        "literal-struct-in-a-group-takes-literals, parameter-takes-one-value, struct-body-keeps-its-dtype-over-no-group, struct-of-one-value-takes-operators-in-a-group, the tables, values-meet-in-count",
        &["polars.time_range"],
    ),
    (
        "literal-struct-in-a-group-takes-literals, strptime-dtype-is-a-time",
        &["Expr.str.strptime"],
    ),
    (
        "literal-struct-in-a-group-takes-literals, struct-body-follows-no-field-of-one-value-in-a-group, struct-body-keeps-its-dtype-over-no-group, struct-of-one-value-takes-operators-in-a-group, the tables, values-meet-in-count",
        &["Expr.filter"],
    ),
    (
        "literal-struct-in-a-group-takes-literals, struct-body-follows-no-field-of-one-value-in-a-group, struct-body-keeps-its-dtype-over-no-group, struct-of-one-value-takes-operators-in-a-group, values-meet-in-count",
        &[
            "Expr.arg_unique",
            "Expr.arr.explode",
            "Expr.drop_nans",
            "Expr.drop_nulls",
            "Expr.explode",
            "Expr.gather_every",
            "Expr.head",
            "Expr.hist",
            "Expr.limit",
            "Expr.list.explode",
            "Expr.mode",
            "Expr.reshape",
            "Expr.rle",
            "Expr.search_sorted",
            "Expr.tail",
            "Expr.unique",
            "Expr.unique_counts",
            "Expr.value_counts",
        ],
    ),
    (
        "literal-struct-in-a-group-takes-literals, the tables",
        &[
            "Expr.arg_true",
            "Expr.arr.join",
            "Expr.bin.reinterpret",
            "Expr.cat.to",
            "Expr.list.join",
            "Expr.name.prefix_fields",
            "Expr.name.suffix_fields",
            "Expr.str.from_code_point",
            "polars.arg_where",
            "polars.date_diff",
        ],
    ),
    ("name-keep-needs-a-column", &["Expr.name.keep"]),
    (
        "struct-body-keeps-its-dtype-over-no-group, struct-body-meets-the-rows",
        &["polars.len", "polars.row_index"],
    ),
];

/// The three rows of [`structs_of`] the column `label` with `t`, a day for each.
fn timed_structs(label: &str) -> DataFrame {
    let days = Series::new("t".into(), [0_i64, 1, 2])
        .cast(&DataType::Datetime(PolarsTimeUnit::Microseconds, None))
        .expect("a moment for each row");
    let mut table = structs_of(label);
    table
        .with_column(days.into())
        .expect("a column of three rows");
    table
}

/// The step that evaluates `held` in `context` of the columns of [`timed_structs`].
fn step_of_a_context(context: &str, held: Value) -> Value {
    let day = json!({ "duration": "1d" });
    let windows = json!({ "index_column": { "columns": ["t"] }, "period": day });
    let aggregated = vec![call(
        "LazyGroupBy.agg",
        json!({ "aggs": many(vec![held.clone()]) }),
    )];
    let selected = |held: Value| {
        step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![held]) }),
        )
    };
    match context {
        "agg" => doc::grouping(
            "s",
            json!({ "by": many(vec![doc::column("k")]) }),
            aggregated,
        ),
        "rolling" => doc::window_grouping("s", "LazyFrame.rolling", windows, aggregated),
        "group_by_dynamic" => doc::window_grouping(
            "s",
            "LazyFrame.group_by_dynamic",
            json!({ "index_column": { "columns": ["t"] }, "every": day }),
            aggregated,
        ),
        "select" => selected(held),
        // The aggregate reads the values of its groups as `element()`.
        "pivot" => step(
            "s",
            "LazyFrame.pivot",
            json!({
                "on": { "columns": ["k"] },
                "on_columns": { "table": "on_k" },
                "index": { "columns": ["n"] },
                "values": { "columns": ["s"] },
                "aggregate_function": doc::then(held, [call("Expr.first", json!({}))]),
            }),
        ),
        _ => unreachable!("no context {context}"),
    }
}

/// The rules `struct-body-keeps-its-dtype-over-no-group` and
/// `struct-body-follows-no-field-of-one-value-in-a-group` keep these forms: each item of each call
/// in both struct bodies, after a column of structs, its first, a head of two and a literal struct,
/// and as the receiver of a struct body inside another after the first struct. Where the walk keeps
/// a form in `agg` or in `rolling`, each engine that runs it over rows gives the same dtype over no
/// row, and no engine panics. Only dtypes are compared over no row. In `agg`, the values of each
/// group are those that `select` gives of the rows of the group. Each entry has a form that the
/// walk keeps, or a recorded reason.
#[test]
fn each_struct_body_that_the_walk_keeps_in_a_group_keeps_its_dtype_over_no_group() {
    let (items, _) = items_of_each_call();
    let not_run: BTreeSet<&str> = NOT_RUN_OVER_NO_GROUP
        .iter()
        .map(|(entry, _)| *entry)
        .collect();
    let receivers: Vec<Value> = std::iter::once(doc::column("s"))
        .chain(structs_of_other_values().map(|(_, held)| held))
        .collect();
    let first = doc::then(doc::column("s"), [call("Expr.first", json!({}))]);
    let mut found = InGroups::default();
    for (entry, item) in items {
        if not_run.contains(entry.as_str()) {
            continue;
        }
        // The item as the receiver of a struct body inside one after the first struct.
        let made = struct_of_x(item.clone());
        let inner = item_beside("Expr.struct.eval", &made, &field_x());
        let nested = doc::then(
            first.clone(),
            [call(
                "Expr.struct.with_fields",
                json!({ "exprs": many(vec![doc::then(
                    inner,
                    [call("Expr.alias", json!({ "name": { "string": "q" } }))],
                )]) }),
            )],
        );
        let bodies = receivers
            .iter()
            .flat_map(|held| STRUCT_BODIES.map(|body| item_beside(body, held, &item)))
            .chain(std::iter::once(nested));
        let table = timed_structs(column_of_an_entry(&entry));
        let held_column = World::get().column(column_of_an_entry(&entry)).name.clone();
        let bare = without_fields(&item, &held_column);
        for held in bodies {
            found.ask(&entry, &held, &bare, &table, false);
        }
    }
    found.assert_recorded(&Recorded {
        lost_outside: &LOSES_WITHOUT_A_STRUCT_BODY,
        panics_outside: &PANICS_WITHOUT_A_STRUCT_BODY,
        differs: &DIFFERS_BY_GROUP,
        bare_held_back: &[],
        unrefused: &[],
        never_kept: &NEVER_KEPT_IN_A_GROUP,
    });
}

/// A struct of `item` under the name `x`. The item is listed with an `alias`, as the walk takes
/// no `named_exprs` of `polars.struct`.
fn struct_of_x(item: Value) -> Value {
    let named = doc::then(
        item,
        [call("Expr.alias", json!({ "name": { "string": "x" } }))],
    );
    expression_from(
        call("polars.struct", json!({ "exprs": many(vec![named]) })),
        Vec::new(),
    )
}

/// The field `x` of `expression`, a struct.
fn field_of_x(expression: Value) -> Value {
    doc::then(
        expression,
        [call(
            "Expr.struct.field",
            json!({ "name": { "field": "x" } }),
        )],
    )
}

/// A value of the dtype of which the walk tells nothing: a field that `struct.field` reads of a
/// struct of a numeric literal without an explicit dtype.
fn untold() -> Value {
    field_of_x(struct_of_x(integer_literal(1)))
}

/// The column of structs `s` followed by `methods`.
fn structs_then(methods: Vec<Value>) -> Value {
    doc::then(doc::column("s"), methods)
}

/// The arguments of `setting` with each expression that `entry` takes, a body apart, given
/// `operand`.
fn given_each_expression(
    entry: &dageist_catalog::Entry,
    setting: &Value,
    operand: &Value,
) -> Value {
    let mut arguments = setting.clone();
    for parameter in entry.parameters() {
        if !matches!(parameter.kind(), dageist_catalog::Kind::Expression(_))
            || parameter.body().is_some()
        {
            continue;
        }
        arguments[parameter.name()] = if parameter.shape() == dageist_catalog::Shape::Many {
            many(vec![operand.clone()])
        } else {
            operand.clone()
        };
    }
    arguments
}

/// The arguments of `function`, `first`, `last` or `all`, with the name `column`.
fn named_columns(function: &str, column: &str) -> Value {
    let parameter = if function == "polars.all" {
        "names"
    } else {
        "columns"
    };
    json!({ parameter: { "list": [{ "columns": [column] }] } })
}

/// Each call of the catalogue after an aggregation, as the receiver of a struct body, with its
/// entry and the column of the world that the field `x` holds. A method follows the first struct
/// of `first()`, `first` of the name or `last` of it, or the field `x` of that struct, of which
/// `polars.struct` makes a struct again. A function is
/// given one of these two in each expression it takes. Each is at each setting of its options,
/// and each expression of a method is as the setting gives it, a literal, an aggregated field and
/// a value of no dtype that the walk tells.
fn receivers_after_an_aggregation() -> Vec<(String, Value, &'static str)> {
    const STRUCTS: &str = "Struct(x: Int64, y: String)";
    let first = || structs_then(vec![call("Expr.first", json!({}))]);
    let first_of_x = || field_of_x(first());
    // The roots that give one value of the column of structs.
    let named = |function: &str, column: &str| {
        expression_from(call(function, named_columns(function, column)), Vec::new())
    };
    let starts = [
        first(),
        named("polars.first", "s"),
        named("polars.last", "s"),
    ];
    let mut receivers = Vec::new();
    let mut given = BTreeSet::new();
    let mut add = |entry: &str, receiver: Value, column: &'static str| {
        if given.insert((receiver.to_string(), column)) {
            receivers.push((entry.to_owned(), receiver, column));
        }
    };
    for entry in dageist_catalog::entries() {
        let function = entry.applies() == dageist_catalog::Applies::Function;
        if !function && entry.applies() != dageist_catalog::Applies::Expression {
            continue;
        }
        let id = entry.id().as_str();
        let column = column_of_an_entry(id);
        let settings = axes::settings(entry, Some(World::get().column(column)))
            .expect("the settings of a call");
        for setting in settings
            .into_iter()
            .filter(|setting| setting.edge_group.is_none())
        {
            if function {
                let of_structs = given_each_expression(entry, &setting.arguments, &first());
                add(
                    id,
                    expression_from(call(id, of_structs), Vec::new()),
                    STRUCTS,
                );
                let of_x = given_each_expression(entry, &setting.arguments, &first_of_x());
                add(
                    id,
                    struct_of_x(expression_from(call(id, of_x), Vec::new())),
                    column,
                );
                continue;
            }
            let operands = [
                None,
                Some(integer_literal(2)),
                Some(first_of_x()),
                Some(untold()),
            ];
            for operand in operands {
                let arguments = match &operand {
                    Some(operand) => given_each_expression(entry, &setting.arguments, operand),
                    None => setting.arguments.clone(),
                };
                for start in &starts {
                    add(
                        id,
                        doc::then(start.clone(), [call(id, arguments.clone())]),
                        STRUCTS,
                    );
                    add(
                        id,
                        struct_of_x(doc::then(
                            field_of_x(start.clone()),
                            [call(id, arguments.clone())],
                        )),
                        column,
                    );
                }
            }
        }
    }
    // Each root that can give one value, with the names of columns and without them, alone and
    // as the value of a struct.
    add("polars.first", starts[1].clone(), STRUCTS);
    add("polars.last", starts[2].clone(), STRUCTS);
    for (function, column) in [
        ("polars.first", "Int64"),
        ("polars.last", "Int64"),
        ("polars.all", "Boolean"),
    ] {
        let name = World::get().column(column).name.clone();
        add(function, struct_of_x(named(function, &name)), column);
        let without = expression_from(call(function, json!({})), Vec::new());
        add(function, struct_of_x(without), column);
    }
    let name = World::get().column("Int64").name.clone();
    let of_two = |function: &str| {
        let column = || doc::column(&name);
        call(function, json!({ "a": column(), "b": column() }))
    };
    for (function, made) in [
        ("polars.len", call("polars.len", json!({}))),
        ("polars.corr", of_two("polars.corr")),
        ("polars.cov", of_two("polars.cov")),
    ] {
        add(
            function,
            struct_of_x(expression_from(made, Vec::new())),
            "Int64",
        );
    }
    add("polars.lit", struct_of_x(integer_literal(1)), "Int64");
    // Calls in a row that give several values of one.
    let plain = |method: &str| call(method, json!({}));
    let exploded = || structs_then(vec![plain("Expr.implode"), plain("Expr.explode")]);
    add("Expr.explode", exploded(), STRUCTS);
    add(
        "Expr.list.explode",
        structs_then(vec![plain("Expr.implode"), plain("Expr.list.explode")]),
        STRUCTS,
    );
    add(
        "Expr.struct.field",
        struct_of_x(field_of_x(exploded())),
        "Int64",
    );
    add(
        "Expr.head",
        doc::then(
            structs_then(vec![plain("Expr.last")]),
            [call("Expr.head", json!({ "n": integer_literal(1) }))],
        ),
        STRUCTS,
    );
    receivers
}

/// The entries of which a struct body in a struct body panics Polars, as no rule refuses: each
/// with why. The panic follows a selection of several columns that takes a column that is no
/// struct, in each of its forms: `all`, `exclude`, `col` of several names or a pattern and `nth`
/// of several indices. The walk cannot tell the fields of what a selection of several columns
/// gives. This test asks `all` and `exclude`.
const PANICS_THAT_NO_RULE_REFUSES: [(&str, &str); 2] = [
    (
        "polars.all",
        "a Polars bug candidate: after a selection of several columns the planner reaches \
         `unreachable!` on a column that is no struct (#292)",
    ),
    (
        "polars.exclude",
        "a Polars bug candidate: after a selection of several columns the planner reaches \
         `unreachable!` on a column that is no struct (#292)",
    ),
];

/// Whether [`PANICS_THAT_NO_RULE_REFUSES`] records `entry`.
fn panics_unrefused(entry: &str) -> bool {
    PANICS_THAT_NO_RULE_REFUSES
        .iter()
        .any(|(recorded, _)| *recorded == entry)
}

/// The entries of which no receiver after an aggregation is kept, by what refuses them.
const NEVER_KEPT_AFTER_AN_AGGREGATION: [(&str, &[&str]); 22] = [
    (
        "Polars, duration-is-valid, rolling-values-are-not-a-struct, struct-body-keeps-its-dtype-over-no-group",
        &[
            "Expr.rolling_mean_by",
            "Expr.rolling_median_by",
            "Expr.rolling_quantile_by",
            "Expr.rolling_std_by",
            "Expr.rolling_var_by",
        ],
    ),
    (
        "Polars, duration-is-valid, struct-body-follows-no-field-of-one-value-in-a-group, struct-body-keeps-its-dtype-over-no-group, the tables",
        &[
            "Expr.rolling_max_by",
            "Expr.rolling_min_by",
            "Expr.rolling_rank_by",
            "Expr.rolling_sum_by",
        ],
    ),
    (
        "Polars, is-in-takes-a-list, struct-body-follows-no-field-of-one-value-in-a-group, struct-body-keeps-its-dtype-over-no-group",
        &["Expr.is_in"],
    ),
    (
        "Polars, struct-body-follows-no-field-of-one-value-in-a-group, struct-body-keeps-its-dtype-over-no-group",
        &["Expr.struct.unnest"],
    ),
    (
        "Polars, struct-body-follows-no-field-of-one-value-in-a-group, struct-body-keeps-its-dtype-over-no-group, the tables",
        &[
            "Expr.arr.join",
            "Expr.bin.find_many",
            "Expr.dt.offset_by",
            "Expr.dt.truncate",
            "Expr.filter",
            "Expr.list.join",
            "Expr.str.contains_any",
            "Expr.str.extract_many",
            "Expr.str.find_many",
            "Expr.str.replace_many",
        ],
    ),
    (
        "Polars, struct-body-keeps-its-dtype-over-no-group",
        &["polars.exclude"],
    ),
    (
        "array-width-is-a-literal, held back, the tables",
        &["polars.linear_spaces"],
    ),
    (
        "bin-labels-are-one-for-each-bin",
        &["Expr.bin_intervals", "Expr.bin_quantiles", "Expr.bin_ranks"],
    ),
    ("cat-to-takes-codes, the tables", &["Expr.cat.to"]),
    ("duration-is-valid", &["Expr.dt.round"]),
    ("element-only-in-a-body", &["polars.element"]),
    ("exclude-follows-a-selection", &["Expr.exclude"]),
    (
        "field-is-of-the-struct, the tables",
        &["Expr.name.prefix_fields", "Expr.name.suffix_fields"],
    ),
    (
        "field-names-fit-the-struct, held back",
        &["Expr.struct.rename_fields"],
    ),
    ("field-stands-in-a-struct-body", &["polars.field"]),
    ("format-places-are-the-arguments", &["polars.format"]),
    (
        "held back, holidays-are-a-list-of-dates",
        &["polars.business_day_count"],
    ),
    (
        "held back, the tables",
        &[
            "polars.date_ranges",
            "polars.datetime_ranges",
            "polars.int_ranges",
        ],
    ),
    ("json-path-is-valid", &["Expr.str.json_path_match"]),
    ("strptime-dtype-is-a-time", &["Expr.str.strptime"]),
    (
        "the tables",
        &[
            "Expr.arg_true",
            "Expr.bin.reinterpret",
            "Expr.str.from_code_point",
            "polars.arg_where",
            "polars.date_diff",
            "polars.date_range",
            "polars.datetime_range",
        ],
    ),
    ("window-index-is-a-column", &["Expr.rolling"]),
];

/// The entries after which the engines give other values of a column beside the struct in a
/// `select`, each with why.
const DIFFERS_IN_A_SELECT: [(&str, &str); 0] = [];

/// The entries after which a column beside the struct panics in both engines in a `select`, each
/// with why.
const PANICS_IN_A_SELECT: [(&str, &str); 0] = [];

const DIFFERS_AFTER_AN_AGGREGATION: [(&str, &str); 0] = [];
const LOSES_AFTER_AN_AGGREGATION: [(&str, &str); 2] = [
    (
        "Expr.gather",
        "the receiver alone loses its dtype: `gather.rs` collects without one (#886)",
    ),
    (
        "Expr.rolling_rank",
        "the receiver alone loses its dtype: `apply.rs` collects a call over no group without one \
         (#886)",
    ),
];
const PANICS_AFTER_AN_AGGREGATION: [(&str, &str); 5] = [
    (
        "Expr.arr.head",
        "`as_array=True` of a column that holds a null array panics, outside a struct body too, a Polars \
         bug candidate (#292)",
    ),
    (
        "Expr.arr.slice",
        "`as_array=True` of a column that holds a null array panics, outside a struct body too, a Polars \
         bug candidate (#292)",
    ),
    (
        "Expr.arr.tail",
        "`as_array=True` of a column that holds a null array panics, outside a struct body too, a Polars \
         bug candidate (#292)",
    ),
    (
        "Expr.diff",
        "a debug build overflows where `diff` drops more values than it has, outside a struct body too, \
         and the release gives a null (#292)",
    ),
    (
        "Expr.get",
        "the receiver alone panics: `get` of a `Struct` index in a group, which the walk cannot tell \
         (#292)",
    ),
];
const BARE_HELD_BACK_AFTER_AN_AGGREGATION: [(&str, &str); 0] = [];

/// The rules of struct bodies keep these forms: a struct body after each call of the catalogue
/// after an aggregation, beside an aggregated item, a plain one and, after a struct whose field is
/// a struct, a struct body of that field. Where the walk keeps a form in `agg` or in `rolling`,
/// each engine that runs it over rows gives the same dtype over no row and no engine panics, and
/// in `agg` the values of each group are those that `select` gives of the rows of the group. Only
/// dtypes are compared over no row. Each entry has a form that the walk keeps, or a recorded
/// reason.
#[test]
fn each_struct_body_after_a_call_that_follows_an_aggregation_keeps_its_dtype_and_values() {
    let aggregated = doc::then(field_x(), [call("Expr.first", json!({}))]);
    let nested = item_beside("Expr.struct.eval", &field_x(), &field_x());
    let not_run: BTreeSet<&str> = NOT_RUN_OVER_NO_GROUP
        .iter()
        .map(|(entry, _)| *entry)
        .collect();
    let mut found = InGroups::default();
    let mut tables: BTreeMap<&str, DataFrame> = BTreeMap::new();
    let mut differs_in_a_select = BTreeSet::new();
    let mut panics_in_a_select = BTreeSet::new();
    let mut compared_in_a_select = 0;
    for (entry, receiver, column) in receivers_after_an_aggregation() {
        if not_run.contains(entry.as_str()) {
            continue;
        }
        let table = tables
            .entry(column)
            .or_insert_with(|| timed_structs(column));
        let mut items = vec![aggregated.clone(), field_x()];
        if column.starts_with("Struct") {
            items.push(nested.clone());
        }
        for item in items {
            let held = item_beside("Expr.struct.eval", &receiver, &item);
            found.ask(&entry, &held, &receiver, table, item == nested);
        }
        // A column is another count than a struct of one value: where the walk keeps it in a
        // `select`, the engines give the same.
        let held = item_beside("Expr.struct.eval", &receiver, &doc::column("n"));
        let text = document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![held]) }),
        )]);
        if matches!(walk_refusal(&text, table), Some(None)) {
            let given: Vec<_> = ENGINES
                .into_iter()
                .map(|engine| given_by(engine, &text, table))
                .collect();
            compared_in_a_select += 1;
            if panic_in_both(&given) {
                println!("a panic in both engines in a select: {text}");
                panics_in_a_select.insert(entry.clone());
            } else if !give_the_same(compared_of(&entry), &given) {
                println!("in a select: {text}\n{given:?}");
                differs_in_a_select.insert(entry.clone());
            }
        }
    }
    let recorded: BTreeSet<String> = DIFFERS_IN_A_SELECT
        .iter()
        .map(|(entry, _)| (*entry).to_owned())
        .collect();
    assert_eq!(differs_in_a_select, recorded);
    let recorded: BTreeSet<String> = PANICS_IN_A_SELECT
        .iter()
        .map(|(entry, _)| (*entry).to_owned())
        .collect();
    assert_eq!(panics_in_a_select, recorded);
    assert!(compared_in_a_select > 0, "no form is compared in a select");
    found.assert_recorded(&Recorded {
        lost_outside: &LOSES_AFTER_AN_AGGREGATION,
        panics_outside: &PANICS_AFTER_AN_AGGREGATION,
        differs: &DIFFERS_AFTER_AN_AGGREGATION,
        bare_held_back: &BARE_HELD_BACK_AFTER_AN_AGGREGATION,
        unrefused: &PANICS_THAT_NO_RULE_REFUSES,
        never_kept: &NEVER_KEPT_AFTER_AN_AGGREGATION,
    });
}

/// What holds a struct body in a nesting, the one that stands closest to the body first.
#[derive(Debug, Clone, Copy)]
enum Around {
    /// An `over` of the whole table or of the group.
    Window,
    /// An `Expr.rolling` of windows of one day, which hold the rows before them.
    Rolling,
    /// An `Expr.rolling` of windows ten days ahead, which each hold no row.
    EmptyRolling,
}

impl Around {
    fn of(self, held: Value) -> Value {
        let windows = |offset: Option<&str>| {
            let mut arguments = json!({
                "index_column": { "columns": ["t"] },
                "period": { "duration": "1d" },
            });
            if let Some(offset) = offset {
                arguments["offset"] = json!({ "duration": offset });
            }
            arguments
        };
        let around = match self {
            Self::Window => call(
                "Expr.over",
                json!({ "partition_by": many(vec![integer_literal(1)]) }),
            ),
            Self::Rolling => call("Expr.rolling", windows(None)),
            Self::EmptyRolling => call("Expr.rolling", windows(Some("10d"))),
        };
        doc::then(held, [around])
    }
}

/// The nestings of a step that groups, or of a `select`, around windows and `Expr.rolling`, each
/// with whether a form of it that the walk refuses loses its dtype. Polars takes no window over
/// the rows of the aggregate of a `pivot`, and no `Expr.rolling` there.
const NESTINGS: [(&str, &[Around], bool); 26] = {
    use Around::{EmptyRolling, Rolling, Window};
    [
        ("agg", &[], true),
        ("agg", &[Window], true),
        ("agg", &[Rolling], true),
        ("agg", &[EmptyRolling], true),
        ("agg", &[Rolling, Window], true),
        ("rolling", &[], true),
        ("rolling", &[Window], true),
        ("rolling", &[Rolling], true),
        ("group_by_dynamic", &[], true),
        ("group_by_dynamic", &[Window], true),
        ("group_by_dynamic", &[Rolling], true),
        ("pivot", &[], true),
        ("pivot", &[Window], false),
        ("pivot", &[Rolling], false),
        ("select", &[], false),
        ("select", &[Window], false),
        ("select", &[Window, Window], false),
        ("select", &[Rolling], true),
        ("select", &[Window, Rolling], true),
        ("select", &[Rolling, Rolling], true),
        ("select", &[Window, EmptyRolling], true),
        // A window of the table is evaluated on no empty table, so these keep their dtype, and
        // the walk refuses them.
        ("select", &[Rolling, Window], false),
        ("select", &[Window, Rolling, Window], false),
        // The windows of the outer `Expr.rolling` hold no row, so what it holds meets no group on
        // a table with rows.
        ("select", &[Window, EmptyRolling, Window], true),
        ("select", &[Rolling, EmptyRolling, Window], true),
        ("select", &[Rolling, EmptyRolling], true),
    ]
};

/// The forms of the rule `struct-body-keeps-its-dtype-over-no-group` in each nesting of a context
/// that groups, a window and `Expr.rolling`: over rows and over no row, a form that the walk keeps
/// has the dtype that the plan gives, and a nesting in which a form that the walk refuses has
/// another one is recorded.
#[test]
fn a_struct_body_keeps_its_dtype_over_no_group_in_each_context() {
    let table = timed_structs("Int64");
    let empty = table.clear();
    let summed = doc::then(field_x(), [call("Expr.sum", json!({}))]);
    let items = [
        field_x(),
        summed.clone(),
        doc::then(
            field_x(),
            [call("Expr.truediv", json!({ "other": summed }))],
        ),
        doc::then(field_x(), [call("Expr.sort", json!({}))]),
        doc::then(field_x(), [call("Expr.cum_sum", json!({}))]),
        expression_from(call("polars.len", json!({})), Vec::new()),
        integer_literal(1),
    ];
    for (context, around, loses) in NESTINGS {
        let mut lost_where_refused = 0;
        let values = if context == "pivot" {
            doc::element()
        } else {
            doc::column("s")
        };
        for receiver in [
            values.clone(),
            doc::then(values.clone(), [call("Expr.first", json!({}))]),
        ] {
            for item in &items {
                let held = item_beside("Expr.struct.eval", &receiver, item);
                let held = around.iter().fold(held, |held, around| around.of(held));
                let text = document(vec![step_of_a_context(context, held)]);
                let refused = walk_refusal(&text, &table).expect("no guard holds these forms");
                let Some(planned) = planned_dtypes(&text, &table) else {
                    continue;
                };
                for engine in ENGINES {
                    let Ok(rows) = given_by(engine, &text, &table) else {
                        continue;
                    };
                    let over_no_row = given_by(engine, &text, &empty);
                    let lost = rows.dtypes() != planned
                        || matches!(&over_no_row, Ok(out) if out.dtypes() != planned);
                    match refused {
                        None => assert!(!lost, "{engine:?} {context} {around:?}: {text}"),
                        Some(RefusalSource::Rule(Rule::StructBodyKeepsItsDtypeOverNoGroup)) => {
                            lost_where_refused += usize::from(lost);
                        }
                        Some(_) => {}
                    }
                }
            }
        }
        assert_eq!(lost_where_refused > 0, loses, "{context} {around:?}");
    }
}

/// The dtypes that the plan of the step of `text` on `table` gives, where Polars plans it.
fn planned_dtypes(text: &str, table: &DataFrame) -> Option<Vec<DataType>> {
    let document = Document::read(text, TimeZonePolicy::Validate).ok()?;
    let on_k = keys_of_a_pivot().lazy();
    let tables = |name: &str| (name == "on_k").then(|| on_k.clone());
    let planned =
        ask::schema_of(&document.steps()[0], 0, table, Connected::tables(&tables))?.ok()?;
    Some(planned.iter_values().cloned().collect())
}

/// The rule `literal-struct-in-a-group-takes-literals` keeps the calls of
/// `dageist_catalog::LITERAL_CALLS` after a field or a literal. Each of them, over each option,
/// runs in a group and in a window in both engines and gives the value that it gives of the literal
/// struct in a `select`.
#[test]
fn each_call_that_keeps_a_literal_runs_after_a_literal_struct_in_a_group_and_a_window() {
    let column = integers_of_the_world();
    let table = structs_of_three_rows();
    let literal = expression_from(
        call(
            "polars.struct",
            json!({ "exprs": many(vec![doc::then(
                integer_literal(5),
                [call("Expr.alias", json!({ "name": { "string": "x" } }))],
            )]) }),
        ),
        Vec::new(),
    );
    for id in dageist_catalog::LITERAL_CALLS {
        let entry = dageist_catalog::entry(id).expect("a catalogued call");
        let settings = axes::settings(entry, Some(&column)).expect("the settings of a call");
        let mut asked = 0;
        for setting in settings
            .into_iter()
            .filter(|setting| setting.edge_group.is_none())
        {
            // Each expression that the call is given is a literal, and then the field.
            for operand in [integer_literal(2), field_x()] {
                let mut arguments = setting.arguments.clone();
                for parameter in entry.parameters() {
                    if !matches!(parameter.kind(), dageist_catalog::Kind::Expression(_)) {
                        continue;
                    }
                    if arguments.get(parameter.name()).is_some() {
                        arguments[parameter.name()] =
                            if parameter.shape() == dageist_catalog::Shape::Many {
                                many(vec![operand.clone()])
                            } else {
                                operand.clone()
                            };
                    }
                }
                let item = doc::then(field_x(), [call(id, arguments)]);
                for (body, held) in
                    STRUCT_BODIES.map(|body| (body, item_beside(body, &literal, &item)))
                {
                    let grouped = document(vec![doc::grouping(
                        "s",
                        json!({ "by": many(vec![doc::column("k")]) }),
                        vec![call(
                            "LazyGroupBy.agg",
                            json!({ "aggs": many(vec![held.clone()]) }),
                        )],
                    )]);
                    let windowed = document(vec![step(
                        "s",
                        "LazyFrame.select",
                        json!({ "exprs": many(vec![doc::then(held, [call(
                        "Expr.over",
                        json!({ "partition_by": many(vec![doc::column("k")]) }),
                    )])]) }),
                    )]);
                    for text in [grouped, windowed] {
                        let (outcome, given) = in_each_engine(&text, &table);
                        if outcome == Outcome::BothRefuse {
                            continue;
                        }
                        assert_eq!(outcome, Outcome::BothAllow, "{body} {id}: {text}");
                        assert!(given.iter().all(Result::is_ok), "{body} {id}: {given:?}");
                        asked += 1;
                    }
                }
                // Followed by an aggregation, the item is none that the rule keeps.
                let summed = doc::then(item, [call("Expr.first", json!({}))]);
                let held = item_beside("Expr.struct.eval", &literal, &summed);
                let grouped = document(vec![doc::grouping(
                    "s",
                    json!({ "by": many(vec![doc::column("k")]) }),
                    vec![call("LazyGroupBy.agg", json!({ "aggs": many(vec![held]) }))],
                )]);
                let refusal = walk_refusal(&grouped, &table);
                assert!(matches!(refusal, Some(Some(_))), "{id}: {grouped}");
            }
        }
        assert!(asked > 0, "no form of {id} is asked");
    }
}

/// The rule `aggregated-body-is-no-constant` and the guard of the harness take a struct body by the
/// struct that it follows: with each call of the catalogue as its item, a body after a literal
/// struct is constant. No body is evaluated.
#[test]
fn an_item_of_each_call_leaves_a_body_after_a_literal_struct_constant() {
    let (items, _) = items_of_each_call();
    let literal = literal_struct_of(5);
    for (entry, item, body) in items
        .iter()
        .flat_map(|(entry, item)| STRUCT_BODIES.map(|body| (entry, item, body)))
    {
        let held = doc::then(
            doc::column("s"),
            [call(
                "Expr.list.agg",
                json!({ "expr": item_beside(body, &literal, item) }),
            )],
        );
        let text = document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![held]) }),
        )]);
        let Ok(document) = Document::read(&text, TimeZonePolicy::Validate) else {
            continue;
        };
        let body = document.steps()[0]
            .call()
            .argument("exprs")
            .and_then(|value| match value {
                ArgumentValue::List(items) => items.first(),
                _ => None,
            })
            .and_then(|value| match value {
                ArgumentValue::Expression(expression) => expression.methods().first(),
                _ => None,
            })
            .cloned()
            .expect("the call of list.agg");
        assert!(dageist_catalog::is_given_a_constant_body(&body), "{entry}");
    }
}
