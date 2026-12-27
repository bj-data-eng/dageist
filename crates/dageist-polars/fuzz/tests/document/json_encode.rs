//! `struct.json_encode` where the walk cannot tell whether the value holds `Binary`, which Polars
//! panics on: where the dtype Polars plans shows the `Binary`, the run refuses the step by the
//! rule `json-encode-takes-no-binary`, at the call where the dtypes of the call give it and at the
//! step otherwise. The run takes each value without a `Binary` that Polars writes here.
//!
//! The walk is given no inner dtype of a `Map` or an extension dtype, and it carries no dtype of a
//! selection of several columns or of a connected list. A step runs on the rows of its table, so a
//! step that the run takes is one that Polars executes.

use crate::support::{
    RequestContext, call, col_call, column_argument, document, engine_context, expression_from,
    fixture_engine, grouping, integer_literal, many, named, step, string_literal, working_rows,
};
use dageist_editor::document::{Document, Outcome, Report};
use dageist_engine_contract::{
    Inputs, ListOrigin, RefusalSource, RunCause, StepRows, TimeZonePolicy,
};
use polars::datatypes::extension::get_extension_type_or_generic;
use polars::prelude::*;
use serde_json::{Value, json};

fn binary(name: &str) -> Series {
    Series::new(name.into(), ["1", "2"])
        .cast(&DataType::Binary)
        .expect("strings as bytes")
}

fn integers(name: &str) -> Series {
    Series::new(name.into(), [1_i64, 2])
}

fn strings(name: &str) -> Series {
    Series::new(name.into(), ["a", "b"])
}

/// A `Map` named `name` of one entry in each row, whose values are those of `values`.
fn map_of(name: &str, values: Series) -> Series {
    let dtype = DataType::Map(Box::new(DataType::String), Box::new(values.dtype().clone()));
    let entries = StructChunked::from_series(
        "".into(),
        2,
        [strings("key"), values.with_name("value".into())].iter(),
    )
    .expect("a key and a value")
    .into_series();
    let row = |at: IdxSize| {
        entries
            .take_slice(&[at])
            .and_then(|entry| entry.implode())
            .expect("a list of the entry")
    };
    let mut lists = row(0);
    lists.append(&row(1)).expect("lists of one dtype");
    lists
        .into_series()
        .with_name(name.into())
        .cast(&dtype)
        .expect("a list of entries as a map")
}

fn extension_of(name: &str, storage: Series) -> Series {
    let extension = get_extension_type_or_generic("dageist.example", storage.dtype(), None);
    storage.with_name(name.into()).into_extension(extension)
}

fn table(columns: Vec<Series>) -> DataFrame {
    DataFrame::new(2, columns.into_iter().map(Column::from).collect()).expect("columns of two rows")
}

/// The table of the steps: `g` groups it, `h` splits a pivot, `i` indexes a window grouping and
/// the other columns hold `Binary` or not, where the walk can tell and where it cannot.
fn frame() -> DataFrame {
    table(vec![
        strings("g"),
        Series::new("h".into(), ["x", "x"]),
        integers("i"),
        strings("t"),
        binary("b"),
        binary("b2"),
        map_of("m", binary("v")),
        map_of("mi", integers("v")),
        extension_of("e", binary("v")),
        extension_of("ei", integers("v")),
        integers("x"),
        integers("d").cast(&DataType::Date).expect("dates"),
        integers("u")
            .cast(&DataType::Duration(TimeUnit::Microseconds))
            .expect("durations"),
        integers("d")
            .cast(&DataType::Date)
            .and_then(|dates| dates.implode())
            .map(|dates| {
                dates
                    .into_series()
                    .new_from_index(0, 2)
                    .with_name("ld".into())
            })
            .expect("lists of dates"),
        Series::new("f".into(), [true, false]),
    ])
}

/// A table whose key is `Binary`, which a step that groups by it leaves out of `all()`.
fn keyed() -> DataFrame {
    table(vec![binary("k"), integers("v")])
}

fn inputs() -> Inputs {
    let engine = fixture_engine();
    let mut inputs = Inputs::new();
    let mut add = |name: &str, frame: DataFrame| {
        inputs
            .add_frame(name, name, &engine.frame_from_lazy(frame.lazy()))
            .expect("a name once");
    };
    add(
        "maps",
        table(vec![
            strings("t"),
            map_of("om", binary("v")),
            map_of("x", binary("v")),
        ]),
    );
    add("integers", table(vec![strings("t"), integers("x")]));
    add(
        "on_h",
        DataFrame::new(1, vec![Column::from(Series::new("h".into(), ["x"]))]).expect("one"),
    );
    inputs
        .add_list(
            "maps_list",
            ListOrigin::Parameter,
            engine.connected_column_from_native(map_of("v", binary("v"))),
        )
        .expect("a name once");
    inputs
}

fn run(step: Value, frame: &DataFrame) -> Report {
    Document::read(&document(vec![step]), TimeZonePolicy::Validate)
        .expect("a document that reads")
        .run_on(
            &inputs(),
            &working_rows(frame),
            engine_context(&RequestContext::within(std::time::Duration::from_secs(
                3600,
            ))),
        )
        .expect("a document that runs")
}

fn json_encode() -> Value {
    call("Expr.struct.json_encode", json!({}))
}

fn method(entry: &str) -> Value {
    call(entry, json!({}))
}

/// `col(column).struct.json_encode()`, then `more`.
fn encoded_then(column: &str, more: Vec<Value>) -> Value {
    let mut methods = vec![json_encode()];
    methods.extend(more);
    expression_from(col_call(column), methods)
}

fn encoded(column: &str) -> Value {
    encoded_then(column, Vec::new())
}

fn made_of(expression: Value) -> Value {
    call("polars.struct", json!({ "exprs": many(vec![expression]) }))
}

fn element() -> Value {
    call("polars.element", json!({}))
}

/// `polars.all()`, as an expression's root.
fn all() -> Value {
    call("polars.all", json!({}))
}

fn select(expression: Value) -> Value {
    step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression]) }),
    )
}

/// A step that groups by `key`, with the calls `then`.
fn grouped(key: &str, then: Vec<Value>) -> Value {
    grouping("s", json!({ "by": many(vec![column_argument(key)]) }), then)
}

fn agg(expression: Value) -> Value {
    call(
        "LazyGroupBy.agg",
        json!({ "named_aggs": named(vec![("out", expression)]) }),
    )
}

fn having(expression: Value) -> Value {
    call(
        "LazyGroupBy.having",
        json!({ "predicates": many(vec![expression]) }),
    )
}

fn len() -> Value {
    method("LazyGroupBy.len")
}

fn join(entry: &str, other: &str, arguments: Value) -> Value {
    let mut arguments = arguments;
    arguments["other"] = json!({ "table": other });
    step("s", entry, arguments)
}

fn pivot(values: &[&str], root: Value, mut methods: Vec<Value>) -> Value {
    methods.push(method("Expr.first"));
    step(
        "s",
        "LazyFrame.pivot",
        json!({
            "on": { "columns": ["h"] },
            "on_columns": { "table": "on_h" },
            "index": { "columns": ["g"] },
            "values": { "columns": values },
            "aggregate_function": expression_from(root, methods),
        }),
    )
}

/// A condition that gives the values of a pivot's group.
fn the_element_where_it_is_not_null() -> Value {
    call(
        "polars.when",
        json!({ "predicates": many(vec![expression_from(
            element(),
            vec![method("Expr.is_not_null")],
        )]) }),
    )
}

/// The step is refused by the rule, and gives the location of the refusal.
fn refused_at(what: &str, step: Value) -> String {
    let report = run(step, &frame());
    let Outcome::Refused(refusal) = report.steps()[0].outcome() else {
        panic!("{what} is refused: {:?}", report.steps()[0].outcome());
    };
    let RunCause::NotAllowed(not_allowed) = refusal.cause() else {
        panic!("a rule refuses {what}: {refusal}");
    };
    let RefusalSource::Rule(rule) = not_allowed.source() else {
        panic!("a rule refuses {what}: {refusal}");
    };
    assert_eq!(rule.name(), "json-encode-takes-no-binary", "{what}");
    refusal.location().to_string()
}

fn assert_refused(what: &str, step: Value) {
    refused_at(what, step);
}

fn assert_runs(what: &str, step: Value, frame: &DataFrame) {
    let report = run(step, frame);
    let found = &report.steps()[0];
    assert!(
        matches!(found.outcome(), Outcome::Valid { .. }),
        "{what} runs: {:?}",
        found.outcome()
    );
    assert!(
        matches!(found.rows(), StepRows::Counted(_)),
        "{what} executes: {:?}",
        found.rows()
    );
}

#[test]
fn json_encode_of_a_hidden_binary_is_refused_by_the_run() {
    let of_two = call(
        "polars.col",
        json!({
            "name": { "columns": ["b"] },
            "more_names": many(vec![json!({ "columns": ["b2"] })]),
        }),
    );
    for (what, expression) in [
        ("a Map", encoded("m")),
        ("an extension", encoded("e")),
        (
            "a struct of a Map",
            expression_from(made_of(column_argument("m")), vec![json_encode()]),
        ),
        (
            "a struct of an extension",
            expression_from(made_of(column_argument("e")), vec![json_encode()]),
        ),
        ("two columns", expression_from(of_two, vec![json_encode()])),
        (
            "a connected list",
            expression_from(json!({ "input": "maps_list" }), vec![json_encode()]),
        ),
    ] {
        assert_eq!(
            refused_at(what, select(expression)),
            "step \"s\", exprs item 1, method 1",
            "{what}"
        );
    }
}

/// `col([b, b2]).alias("y").struct.json_encode()`, then `more`. The receiver alone names two
/// columns `y`, which Polars refuses in a `select`.
fn two_columns_named_alike(more: Vec<Value>) -> Value {
    let of_two = call(
        "polars.col",
        json!({
            "name": { "columns": ["b"] },
            "more_names": many(vec![json!({ "columns": ["b2"] })]),
        }),
    );
    let mut methods = vec![
        call("Expr.alias", json!({ "name": { "string": "y" } })),
        json_encode(),
    ];
    methods.extend(more);
    expression_from(of_two, methods)
}

/// A step that groups by `g` and gives `expression` to `agg` under the names it has.
fn aggregated(expression: Value) -> Value {
    grouped(
        "g",
        vec![call(
            "LazyGroupBy.agg",
            json!({ "aggs": many(vec![expression]) }),
        )],
    )
}

#[test]
fn json_encode_of_binary_columns_named_alike_is_refused_as_a_key_of_sort() {
    let location = refused_at(
        "a key of sort",
        step(
            "s",
            "LazyFrame.sort",
            json!({ "by": many(vec![two_columns_named_alike(Vec::new())]) }),
        ),
    );
    assert_eq!(location, "step \"s\", by item 1, method 2");
}

#[test]
fn json_encode_of_binary_columns_named_alike_is_refused_as_a_key_of_unique() {
    let location = refused_at(
        "a key of unique",
        step(
            "s",
            "LazyFrame.unique",
            json!({ "subset": many(vec![two_columns_named_alike(Vec::new())]) }),
        ),
    );
    assert_eq!(location, "step \"s\", subset item 1, method 2");
}

#[test]
fn json_encode_of_binary_columns_that_name_keep_names_apart_is_refused_in_select() {
    let location = refused_at(
        "name.keep in select",
        select(two_columns_named_alike(vec![method("Expr.name.keep")])),
    );
    assert_eq!(location, "step \"s\", exprs item 1, method 2");
}

#[test]
fn json_encode_of_binary_columns_that_name_keep_names_apart_is_refused_in_agg() {
    let location = refused_at(
        "name.keep in agg",
        aggregated(two_columns_named_alike(vec![method("Expr.name.keep")])),
    );
    assert_eq!(location, "step \"s\", method 1, aggs item 1, method 2");
}

#[test]
fn json_encode_of_a_hidden_binary_is_refused_in_each_position_of_a_step() {
    let one = || many(vec![encoded("m")]);
    for (what, step) in [
        (
            "with_columns",
            step("s", "LazyFrame.with_columns", json!({ "exprs": one() })),
        ),
        (
            "a predicate of filter",
            step(
                "s",
                "LazyFrame.filter",
                json!({ "predicates": many(vec![encoded_then(
                    "m",
                    vec![method("Expr.is_not_null")],
                )]) }),
            ),
        ),
        (
            "a constraint of filter",
            step(
                "s",
                "LazyFrame.filter",
                json!({ "constraints": { "pairs": [[{ "columns": ["t"] }, encoded("m")]] } }),
            ),
        ),
        (
            "a key of sort",
            step("s", "LazyFrame.sort", json!({ "by": one() })),
        ),
        (
            "a key of unique",
            step("s", "LazyFrame.unique", json!({ "subset": one() })),
        ),
        (
            "a predicate of when",
            select(expression_from(
                call(
                    "polars.when",
                    json!({ "predicates": many(vec![encoded_then(
                        "m",
                        vec![method("Expr.is_not_null")],
                    )]) }),
                ),
                vec![
                    call("When.then", json!({ "statement": integer_literal(1) })),
                    call("Then.otherwise", json!({ "statement": integer_literal(0) })),
                ],
            )),
        ),
        (
            "a key of over",
            select(expression_from(
                col_call("i"),
                vec![
                    method("Expr.sum"),
                    call("Expr.over", json!({ "partition_by": one() })),
                ],
            )),
        ),
        (
            "a key of sort_by",
            select(expression_from(
                col_call("i"),
                vec![call("Expr.sort_by", json!({ "by": one() }))],
            )),
        ),
        (
            "left_on of a join",
            join(
                "LazyFrame.join",
                "integers",
                json!({ "left_on": one(), "right_on": many(vec![column_argument("t")]) }),
            ),
        ),
        (
            "right_on of a join",
            join(
                "LazyFrame.join",
                "maps",
                json!({
                    "left_on": many(vec![column_argument("t")]),
                    "right_on": many(vec![encoded("om")]),
                }),
            ),
        ),
        (
            "a predicate of join_where",
            join(
                "LazyFrame.join_where",
                "maps",
                json!({ "predicates": many(vec![encoded_then(
                    "om",
                    vec![call("Expr.ne", json!({ "other": column_argument("g") }))],
                )]) }),
            ),
        ),
        (
            "a key of group_by",
            grouping("s", json!({ "by": one() }), vec![len()]),
        ),
        (
            "a key of rolling",
            json!({
                "id": "s",
                "call": call("LazyFrame.rolling", json!({
                    "index_column": { "columns": ["i"] },
                    "period": { "duration": "2i" },
                    "group_by": one(),
                })),
                "methods": [len()],
            }),
        ),
        ("an aggregate", grouped("g", vec![agg(encoded("m"))])),
        (
            "a predicate of having",
            grouped(
                "g",
                vec![
                    having(encoded_then(
                        "m",
                        vec![method("Expr.first"), method("Expr.is_not_null")],
                    )),
                    len(),
                ],
            ),
        ),
    ] {
        assert_refused(what, step);
    }
}

/// `on` of a join is read against the other table too, where `x` is a `Map` of `Binary` values
/// and the table of the step holds integers.
#[test]
fn json_encode_of_a_binary_in_the_other_table_of_a_join_is_refused() {
    let location = refused_at(
        "on of a join",
        join(
            "LazyFrame.join",
            "maps",
            json!({ "on": many(vec![encoded("x")]) }),
        ),
    );
    assert_eq!(location, "step \"s\"");
}

#[test]
fn json_encode_of_a_hidden_binary_is_refused_in_a_pivot() {
    let encode = || vec![json_encode()];
    let chosen = || {
        vec![
            call(
                "When.then",
                json!({ "statement": expression_from(element(), Vec::new()) }),
            ),
            call(
                "Then.otherwise",
                json!({ "statement": expression_from(element(), Vec::new()) }),
            ),
            json_encode(),
        ]
    };
    let made = || made_of(expression_from(element(), Vec::new()));
    for (what, step) in [
        ("the values of a Map", pivot(&["m"], element(), encode())),
        (
            "the values of an integer and a Map",
            pivot(&["i", "m"], element(), encode()),
        ),
        ("a struct of Binary values", pivot(&["b"], made(), encode())),
        ("a struct of Map values", pivot(&["m"], made(), encode())),
    ] {
        assert_eq!(refused_at(what, step), "step \"s\"", "{what}");
    }
    // The walk follows a condition of the elements of a `Binary` column, and refuses the call.
    let condition = pivot(&["b"], the_element_where_it_is_not_null(), chosen());
    assert_eq!(
        refused_at("a condition of Binary values", condition),
        "step \"s\", aggregate_function, method 3"
    );
}

#[test]
fn json_encode_of_a_value_polars_takes_runs_in_a_step_that_groups_by_binary() {
    let but = || {
        call(
            "polars.exclude",
            json!({ "columns": { "columns": ["zz"] } }),
        )
    };
    let of_all = || made_of(expression_from(all(), Vec::new()));
    for (what, root) in [
        ("all", all()),
        ("exclude", but()),
        ("a struct of all", of_all()),
    ] {
        let encoded = || expression_from(root.clone(), vec![json_encode()]);
        assert_runs(
            &format!("an aggregate of {what}"),
            grouped("k", vec![agg(encoded())]),
            &keyed(),
        );
        let kept = expression_from(
            root.clone(),
            vec![
                json_encode(),
                method("Expr.first"),
                method("Expr.is_not_null"),
            ],
        );
        assert_runs(
            &format!("a predicate of having of {what}"),
            grouped("k", vec![having(kept), len()]),
            &keyed(),
        );
    }
}

#[test]
fn json_encode_of_a_value_polars_takes_runs_in_a_pivot_and_a_join() {
    let made = made_of(expression_from(element(), Vec::new()));
    for (what, step) in [
        (
            "the values of integers",
            pivot(&["i"], element(), vec![json_encode()]),
        ),
        (
            "a struct of integer values",
            pivot(&["i"], made, vec![json_encode()]),
        ),
        (
            "the values of a Map of integers",
            pivot(&["mi"], element(), vec![json_encode()]),
        ),
        (
            "on of a join of integers",
            join(
                "LazyFrame.join",
                "integers",
                json!({ "on": many(vec![column_argument("t")]) }),
            ),
        ),
        (
            "a predicate of join_where",
            join(
                "LazyFrame.join_where",
                "integers",
                json!({ "predicates": many(vec![expression_from(
                    made_of(column_argument("x")),
                    vec![
                        json_encode(),
                        call("Expr.ne", json!({ "other": string_literal("") })),
                    ],
                )]) }),
            ),
        ),
    ] {
        assert_runs(what, step, &frame());
    }
}

#[test]
fn json_encode_of_a_map_or_an_extension_without_binary_runs() {
    for column in ["mi", "ei"] {
        for expression in [
            encoded(column),
            expression_from(made_of(column_argument(column)), vec![json_encode()]),
        ] {
            assert_runs(column, select(expression), &frame());
        }
    }
}

/// A `select` of `value`, then `struct.json_encode`, runs. Polars plans each value given here with
/// an unknown part, `Unknown` or `List(Unknown)`: a list or a condition of a temporal value and an
/// integer literal without a dtype. It writes each to JSON.
fn assert_runs_as_json(what: &str, value: Value) {
    let mut encoded = value;
    encoded["expression"]["methods"]
        .as_array_mut()
        .expect("methods")
        .push(json_encode());
    assert_runs(what, select(encoded), &frame());
}

/// `col(column).list.concat(1)`.
fn concatenated(column: &str) -> Value {
    expression_from(
        col_call(column),
        vec![call(
            "Expr.list.concat",
            json!({ "other": many(vec![integer_literal(1)]) }),
        )],
    )
}

/// `when(f).then(column).otherwise(1)`.
fn column_or_one(column: &str) -> Value {
    expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![column_argument("f")]) }),
        ),
        vec![
            call("When.then", json!({ "statement": column_argument(column) })),
            call("Then.otherwise", json!({ "statement": integer_literal(1) })),
        ],
    )
}

#[test]
fn json_encode_of_a_date_concatenated_with_a_number_runs() {
    assert_runs_as_json("list.concat of a Date", concatenated("d"));
}

#[test]
fn json_encode_of_lists_of_dates_concatenated_with_a_number_runs() {
    assert_runs_as_json("list.concat of a List(Date)", concatenated("ld"));
}

#[test]
fn json_encode_of_a_condition_of_a_date_and_a_number_runs() {
    assert_runs_as_json("a condition of a Date", column_or_one("d"));
}

#[test]
fn json_encode_of_a_condition_of_a_duration_and_a_number_runs() {
    assert_runs_as_json("a condition of a Duration", column_or_one("u"));
}

#[test]
fn json_encode_of_a_list_of_a_date_and_a_number_runs() {
    let listed = call(
        "polars.concat_list",
        json!({
            "exprs": column_argument("d"),
            "more_exprs": many(vec![integer_literal(1)]),
        }),
    );
    assert_runs_as_json("concat_list of a Date", expression_from(listed, Vec::new()));
}

#[test]
fn json_encode_of_a_struct_of_a_date_concatenated_with_a_number_runs() {
    assert_runs_as_json(
        "a struct of list.concat",
        expression_from(made_of(concatenated("d")), Vec::new()),
    );
}
