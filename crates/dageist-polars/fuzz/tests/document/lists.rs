//! The methods of the `list` and the `arr` namespaces that take no expression argument, on a
//! column of lists or arrays of every scalar inner dtype.
//!
//! The catalogue and focused walk checks are here, along with expressions that must never reach a
//! Polars panic. The exhaustive agreement grids live in the engine's fuzz package.

use crate::support::{
    RequestContext, call, col_call, col_then, column_argument, document, engine_context,
    expression_from, fixture_engine, grouping, integer_literal, many, native_dtype, step,
    working_rows,
};
use std::collections::{BTreeMap, BTreeSet};

use dageist_catalog::allowed::{Inner, Representative};
use dageist_editor::allowed::After;
use dageist_editor::document::{Document, Outcome, Report};
use dageist_engine_contract::{
    Dtype, Inputs, RefusalSource, Resolution, Rule, RunCause, Scalar, ScalarValue, Segment, StepId,
    StepRows, TimeZonePolicy,
};
use dageist_polars::polars_types::from_polars_dtype;
use dageist_polars_fuzz::polars_example_dtype;
use dageist_polars_fuzz::world::values_of;
use polars::prelude::*;
use serde_json::{Value, json};

/// The methods under test, each with the words that set its options, as Python builds the call.
/// A method that takes an option is asked with its default and with each word.
fn methods() -> Vec<(&'static str, &'static str, Value)> {
    let mut all = Vec::new();
    for namespace in ["list", "arr"] {
        for name in [
            "len", "sum", "mean", "median", "min", "max", "first", "last", "n_unique", "arg_max",
            "arg_min",
        ] {
            all.push((namespace, name, json!({})));
        }
        all.push((namespace, "reverse", json!({})));
        all.push((namespace, "explode", json!({})));
        all.push((
            namespace,
            "explode",
            json!({ "empty_as_null": { "boolean": true }, "keep_nulls": { "boolean": false } }),
        ));
        for name in ["std", "var"] {
            all.push((namespace, name, json!({})));
            all.push((namespace, name, json!({ "ddof": { "integer": 0 } })));
        }
        for name in ["any", "all"] {
            all.push((namespace, name, json!({})));
            all.push((
                namespace,
                name,
                json!({ "ignore_nulls": { "boolean": false } }),
            ));
        }
        all.push((namespace, "sort", json!({})));
        all.push((
            namespace,
            "sort",
            json!({ "descending": { "boolean": true } }),
        ));
        all.push((
            namespace,
            "sort",
            json!({ "nulls_last": { "boolean": true } }),
        ));
        all.push((namespace, "unique", json!({})));
        all.push((
            namespace,
            "unique",
            json!({ "maintain_order": { "boolean": true } }),
        ));
    }
    all.push(("list", "drop_nulls", json!({})));
    all.push(("arr", "to_list", json!({})));
    all
}

// ---------------------------------------------------------------------------
// The table

/// The column of lists or arrays of the class `class`, as the world makes it: a list of two
/// values, a null, and a list of a scalar, where the values of an array are two in every row.
fn nested(class: Representative, name: &str) -> Series {
    assert!(class.is_nested(), "{class} is a list or an array");
    values_of(class, name).unwrap_or_else(|| panic!("values of {class}"))
}

/// The name of the column that holds lists or arrays of `class`.
fn column_of(class: Representative) -> String {
    class.name().replace(['(', ')', ','], "_").replace(' ', "")
}

/// The column of arrays of three integers.
const WIDE: &str = "arr_wide";

/// The columns that are no class of the tables: lists of lists, of arrays and of lists of structs.
const BEYOND: [&str; 3] = ["deep_list", "deep_array", "deep_struct"];

/// Two columns of one `Struct` dtype, and one of another.
const FIRST: &str = "first_struct";
const SECOND: &str = "second_struct";
const OTHER: &str = "other_struct";

/// The columns of `Decimal` values of a precision below 38 and of 38.
const NARROW_DECIMAL: &str = "narrow_decimal";
const WIDE_DECIMAL: &str = "wide_decimal";

/// The column of lists of structs of one integer field, and that of lists of structs of one date.
const ONE_FIELD: &str = "one_field";
const ONE_DATE_FIELD: &str = "one_date_field";

fn frame() -> DataFrame {
    let mut columns: Vec<Column> = Vec::new();
    for class in Representative::ALL
        .into_iter()
        .filter(|class| class.is_nested())
    {
        columns.push(nested(class, &column_of(class)).into());
    }
    let ints = |name: &str, rows: [Option<i64>; 3]| Series::new(name.into(), rows);
    // A list of lists, of arrays and of lists of structs: no class, and the methods are asked of
    // them to see that the walk says nothing.
    columns.push(
        ListChunked::from_iter([
            Some(ListChunked::from_iter([Some(Series::new("".into(), [1_i64, 3]))]).into_series()),
            None,
            Some(ListChunked::from_iter([Some(Series::new("".into(), [3_i64]))]).into_series()),
        ])
        .into_series()
        .with_name("deep_list".into())
        .into(),
    );
    // Lists of arrays and lists of lists of structs: a row holds the one array, or the one list.
    let arrays = nested(Representative::Array(Inner::Int64), "");
    columns.push(
        ListChunked::from_iter([
            Some(arrays.slice((0_usize, 1))),
            None,
            Some(arrays.slice((2_usize, 1))),
        ])
        .into_series()
        .with_name("deep_array".into())
        .into(),
    );
    let one_struct = |x: i64| {
        StructChunked::from_series("".into(), 1, [Series::new("x".into(), [x])].iter())
            .expect("a struct")
            .into_series()
    };
    let lists_of_one = |name: &str| {
        ListChunked::from_iter([Some(one_struct(1)), None, Some(one_struct(3))])
            .into_series()
            .with_name(name.into())
    };
    columns.push(lists_of_one(ONE_FIELD).into());
    let dated = DataType::List(Box::new(DataType::Struct(vec![
        polars::prelude::Field::new("x".into(), DataType::Date),
    ])));
    columns.push(
        lists_of_one(ONE_DATE_FIELD)
            .cast(&dated)
            .expect("integers cast to dates")
            .into(),
    );
    let lists = lists_of_one("");
    columns.push(
        ListChunked::from_iter([
            Some(lists.slice((0_usize, 1))),
            None,
            Some(lists.slice((2_usize, 1))),
        ])
        .into_series()
        .with_name("deep_struct".into())
        .into(),
    );
    // Empty lists.
    columns.push(
        ListChunked::from_iter([
            Some(Series::new("".into(), Vec::<i64>::new())),
            None,
            Some(Series::new("".into(), Vec::<i64>::new())),
        ])
        .into_series()
        .with_name("empty_lists".into())
        .into(),
    );
    // Arrays of three, which are not the width the tables measured arrays at.
    columns.push(
        ListChunked::from_iter([
            Some(Series::new("".into(), [1_i64, 3, 2])),
            None,
            Some(Series::new("".into(), [3_i64, 1, 2])),
        ])
        .into_series()
        .with_name(WIDE.into())
        .cast(&DataType::Array(Box::new(DataType::Int64), 3))
        .expect("lists of three cast to arrays of three")
        .into(),
    );
    columns.extend(depth_two_columns());
    columns.push(ints("a", [Some(1), Some(2), Some(3)]).into());
    // Receivers of the `Null` dtype and of `Date`, beside the integers and the strings.
    columns.push(Series::new_null("n".into(), 3).into());
    columns.push(
        ints("d", [Some(1), Some(2), Some(3)])
            .cast(&DataType::Date)
            .expect("integers cast to dates")
            .into(),
    );
    // One group of all three rows, so that the first two values of it, which a window refuses where
    // they are not as many as the group, are not by chance as many as the group has.
    columns.push(ints("k", [Some(1), Some(1), Some(1)]).into());
    columns.push(Series::new("g".into(), ["x", "y", "x"]).into());
    columns.push(Series::new("f".into(), [true, false, true]).into());
    let bytes: [&[u8]; 3] = [b"a", b"b", b"c"];
    columns.push(Series::new("bytes".into(), bytes).into());
    for (name, precision) in [(NARROW_DECIMAL, 10), (WIDE_DECIMAL, 38)] {
        columns.push(
            ints(name, [Some(1), Some(2), Some(3)])
                .cast(&DataType::Decimal(precision, 2))
                .expect("integers cast to decimals")
                .into(),
        );
    }
    for (name, field) in [(FIRST, "a"), (SECOND, "a"), (OTHER, "b")] {
        let values = Series::new(field.into(), [1_i64, 2, 3]);
        columns.push(
            StructChunked::from_series(name.into(), 3, [values].iter())
                .expect("a struct of one field")
                .into_series()
                .into(),
        );
    }
    DataFrame::new(3, columns).expect("columns of three rows")
}

fn inputs() -> Inputs {
    let mut inputs = Inputs::new();
    inputs
        .add_frame(
            "other",
            "Other",
            &fixture_engine().frame_from_lazy(
                df!("ra" => ["x", "y", "z"], "rk" => [1_i64, 2, 3])
                    .expect("the other table")
                    .lazy(),
            ),
        )
        .expect("a first input");
    inputs
        .add_frame(
            "on_g",
            "Values of g",
            &fixture_engine().frame_from_lazy(df!("g" => ["x", "y"]).expect("the values").lazy()),
        )
        .expect("a second input");
    inputs
}

// ---------------------------------------------------------------------------
// What Polars and the walk say

/// Whether Polars runs the step on the rows.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Said {
    Accepts,
    Refuses,
}

fn polars_says(report: &Report) -> Said {
    let step = &report.steps()[0];
    match (step.outcome(), step.rows()) {
        (Outcome::Valid { .. }, StepRows::Counted(_)) => Said::Accepts,
        _ => Said::Refuses,
    }
}

/// Where the expression under test stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Context {
    Select,
    Sort,
    PivotAggregate,
}

/// The step that holds the expression, and the way from the step to the expression.
fn step_of(context: Context, column: &str, methods: Vec<Value>) -> (Value, Vec<Segment>) {
    let held = || expression_from(col_call(column), methods.clone());
    let item = |parameter: &str| vec![Segment::Parameter(parameter.to_owned()), Segment::Item(0)];
    match context {
        Context::Select => (
            step(
                "s",
                "LazyFrame.select",
                json!({ "exprs": many(vec![held()]) }),
            ),
            item("exprs"),
        ),
        Context::Sort => (
            step("s", "LazyFrame.sort", json!({ "by": many(vec![held()]) })),
            item("by"),
        ),
        Context::PivotAggregate => (
            step(
                "s",
                "LazyFrame.pivot",
                json!({
                    "on": { "columns": ["g"] },
                    "on_columns": { "table": "on_g" },
                    "index": { "columns": ["k"] },
                    "values": { "columns": [column] },
                    "aggregate_function": expression_from(
                        call("polars.element", json!({})),
                        methods,
                    ),
                }),
            ),
            vec![Segment::Parameter("aggregate_function".to_owned())],
        ),
    }
}

// ---------------------------------------------------------------------------
// The sweeps

/// A call of a method whose answer depends on the element, after a list or an array that the tables
/// are not measured on for it, is not run: Polars panics on some of them, as it does on `diff` of
/// an array of `Null` and on arithmetic of a list of `Null` with a null or a `true`.
#[test]
fn a_call_the_tables_do_not_measure_is_refused_before_polars_is_asked() {
    let boolean = |value: Option<bool>| {
        expression_from(
            call("polars.lit", json!({ "value": { "boolean": value } })),
            vec![],
        )
    };
    let mut reached = Vec::new();
    let mut asked = 0;
    for class in [
        Representative::List(Inner::Null),
        Representative::Array(Inner::Null),
        Representative::List(Inner::Time),
        Representative::Array(Inner::Duration),
    ] {
        let column = column_of(class);
        let mut calls = vec![("diff".to_owned(), call("Expr.diff", json!({})))];
        for method in ["add", "sub", "mul", "floordiv", "mod"] {
            for (name, other) in [("null", boolean(None)), ("true", boolean(Some(true)))] {
                calls.push((
                    format!("{method} {name}"),
                    call(&format!("Expr.{method}"), json!({ "other": other })),
                ));
            }
        }
        for (label, method) in calls {
            asked += 1;
            let held = expression_from(col_call(&column), vec![method]);
            let document = Document::read(
                &document(vec![step(
                    "s",
                    "LazyFrame.select",
                    json!({ "exprs": many(vec![held]) }),
                )]),
                TimeZonePolicy::Validate,
            )
            .expect("a document");
            let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                document.run_on(
                    &inputs(),
                    &working_rows(&frame()),
                    engine_context(&RequestContext::within(std::time::Duration::from_secs(
                        3600,
                    ))),
                )
            }));
            let refused_before_polars = matches!(
                &ran,
                Ok(Ok(report)) if matches!(
                    report.steps()[0].outcome(),
                    Outcome::Refused(refusal) if matches!(refusal.cause(), RunCause::NotAllowed(_))
                )
            );
            if !refused_before_polars {
                reached.push(format!("{column} {label}"));
            }
        }
    }
    assert!(
        reached.is_empty(),
        "{} of {asked} calls are not refused before Polars is asked: {reached:?}",
        reached.len()
    );
}

/// The calls that follow a method, each by what it says: every method of an expression that needs
/// no argument, and the few that slice, filter or group by an argument the test gives.
fn followers() -> Vec<(String, Value)> {
    let mut all: Vec<(String, Value)> = dageist_catalog::entries()
        .iter()
        .filter(|entry| entry.applies() == dageist_catalog::Applies::Expression)
        .filter(|entry| {
            entry
                .parameters()
                .iter()
                .all(|parameter| !parameter.is_needed())
        })
        .map(|entry| {
            (
                entry.id().as_str().to_owned(),
                call(entry.id().as_str(), json!({})),
            )
        })
        .collect();
    let given =
        |entry: &str, arguments: Value| (format!("{entry} {arguments}"), call(entry, arguments));
    all.extend([
        given("Expr.head", json!({ "n": integer_literal(1) })),
        given("Expr.tail", json!({ "n": integer_literal(1) })),
        given("Expr.limit", json!({ "n": integer_literal(1) })),
        given("Expr.shift", json!({ "n": integer_literal(1) })),
        given("Expr.gather_every", json!({ "n": integer_literal(1) })),
        given("Expr.gather", json!({ "indices": integer_literal(0) })),
        given(
            "Expr.slice",
            json!({ "offset": integer_literal(0), "length": integer_literal(2) }),
        ),
        given("Expr.top_k", json!({ "k": integer_literal(1) })),
        given("Expr.filter", json!({ "predicate": column_argument("f") })),
        given(
            "Expr.over",
            json!({ "partition_by": many(vec![column_argument("g")]) }),
        ),
        given(
            "Expr.over join",
            json!({
                "partition_by": many(vec![column_argument("g")]),
                "mapping_strategy": { "choice": "join" },
            }),
        ),
    ]);
    all
}

/// No method of these, followed by any call, is run into a panic of Polars': a combination that
/// panics is refused before Polars is asked, by a rule or by what the tables say, or the method is
/// not offered. A panic on a thread of Polars' own can leave its streaming executor broken for
/// every query after it, and the host does not catch one.
#[test]
fn no_method_followed_by_any_call_is_run_into_a_panic_of_polars() {
    let classes: Vec<Representative> = [
        Inner::Int64,
        Inner::String,
        Inner::Float64,
        Inner::Date,
        Inner::Null,
    ]
    .into_iter()
    .flat_map(|inner| [Representative::List(inner), Representative::Array(inner)])
    .collect();
    let mut panicked: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut asked = 0;
    let followers = followers();
    for class in classes {
        let column = column_of(class);
        for (namespace, name, arguments) in methods() {
            let base = call(&format!("Expr.{namespace}.{name}"), arguments.clone());
            for (follower, method) in &followers {
                for context in [Context::Select, Context::Sort, Context::PivotAggregate] {
                    // The contexts are asked of the calls that slice or aggregate: a sort key and a
                    // pivot's aggregate are a scalar or the rows.
                    if context != Context::Select
                        && ![
                            "first", "last", "head", "tail", "n_unique", "sum", "min", "unique",
                        ]
                        .iter()
                        .any(|word| follower.to_lowercase().contains(&format!("expr.{word}")))
                    {
                        continue;
                    }
                    // The linear `interpolate` of a `Boolean`, which `all` and `any` give, gives
                    // the values under the dtype of the schema, on which Polars can panic (a
                    // Polars bug candidate, #292), which the grids of `interpolate` name: it is no
                    // panic of these methods.
                    if follower == "Expr.interpolate" && matches!(name, "all" | "any") {
                        continue;
                    }
                    asked += 1;
                    let methods = vec![base.clone(), method.clone()];
                    let (value, _) = step_of(context, &column, methods);
                    let Ok(document) =
                        Document::read(&document(vec![value]), TimeZonePolicy::Validate)
                    else {
                        continue;
                    };
                    let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        document.run_on(
                            &inputs(),
                            &working_rows(&frame()),
                            engine_context(&RequestContext::within(
                                std::time::Duration::from_secs(3600),
                            )),
                        )
                    }));
                    if ran.is_err() {
                        panicked
                            .entry(format!("{namespace}.{name} {arguments} then {follower}"))
                            .or_default()
                            .push(format!("{column} in {context:?}"));
                    }
                }
            }
        }
    }
    let mut by_method: BTreeMap<&str, (usize, BTreeSet<&str>, &str)> = BTreeMap::new();
    for (expression, where_) in &panicked {
        let (method, follower) = expression.split_once(" then ").unwrap_or((expression, ""));
        let slot = by_method
            .entry(method)
            .or_insert_with(|| (0, BTreeSet::new(), where_[0].as_str()));
        slot.0 += 1;
        slot.1.extend(where_.iter().map(String::as_str).take(1));
        slot.2 = follower;
    }
    assert!(
        panicked.is_empty(),
        "{} chains of {asked} reach a panic of Polars', of {} methods:\n{}",
        panicked.len(),
        by_method.len(),
        by_method
            .iter()
            .map(|(method, (count, classes, follower))| format!(
                "{method}: {count} chains, as {follower} on {classes:?}"
            ))
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// What the walk claims after the expression, and what Polars gives: the class the walk says the
/// last call gives (`None` where it refused or does not know), and the dtype Polars resolved.
fn claimed_and_given(expression: Value) -> (Option<Representative>, Option<DataType>) {
    let path = vec![Segment::Parameter("exprs".to_owned()), Segment::Item(0)];
    let document = Document::read(
        &document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression]) }),
        )]),
        TimeZonePolicy::Validate,
    )
    .expect("a document");
    let report = document
        .run_on(
            &inputs(),
            &working_rows(&frame()),
            engine_context(&RequestContext::within(std::time::Duration::from_secs(
                3600,
            ))),
        )
        .expect("the table has a schema");
    let walked = report.steps()[0]
        .walk()
        .expressions()
        .iter()
        .find(|walked| walked.location().path() == path)
        .and_then(|walked| walked.insertion_points().last().copied().flatten())
        .and_then(|insertion_point| match insertion_point.after() {
            After::Value { dtype, .. } => Some(dtype),
            _ => None,
        });
    let given = report.steps()[0]
        .expressions()
        .iter()
        .find(|traced| traced.location().path() == path)
        .and_then(|traced| match traced.methods().last()? {
            Resolution::Dtype(dtype) => Some(native_dtype(dtype)),
            _ => report.steps()[0].schema().and_then(|schema| {
                schema
                    .iter()
                    .next()
                    .map(|field| native_dtype(field.dtype()))
            }),
        });
    (walked, given)
}

/// Two operands that are `Array`s of width 2 and 3 give no `Array`: Polars refuses to add them and
/// gives a `List` where it fills one with the other or takes one for a value and the other for
/// another of a condition, so the walk, which carries the width of an array, never claims an array
/// for them, and claims one where the widths are the same.
#[test]
fn operands_of_different_array_widths_give_no_array_and_those_of_one_width_do() {
    let two = column_of(Representative::Array(Inner::Int64));
    let three = WIDE;
    let on = |column: &str, methods: Vec<Value>| expression_from(col_call(column), methods);
    let true_literal = || {
        expression_from(
            call("polars.lit", json!({ "value": { "boolean": true } })),
            vec![],
        )
    };
    let condition = |then: &str, otherwise: &str| {
        expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![true_literal()]) }),
            ),
            vec![
                call("When.then", json!({ "statement": column_argument(then) })),
                call(
                    "Then.otherwise",
                    json!({ "statement": column_argument(otherwise) }),
                ),
            ],
        )
    };
    let met = [
        (
            "an array of two plus an array of three",
            on(
                &two,
                vec![call("Expr.add", json!({ "other": column_argument(three) }))],
            ),
        ),
        (
            "an array of two filled with an array of three",
            on(
                &two,
                vec![call(
                    "Expr.fill_null",
                    json!({ "value": column_argument(three) }),
                )],
            ),
        ),
        (
            "an array of three filled with an array of two",
            on(
                three,
                vec![call(
                    "Expr.fill_null",
                    json!({ "value": column_argument(&two) }),
                )],
            ),
        ),
        (
            "a condition of an array of two and of three",
            condition(&two, three),
        ),
        (
            "a condition of an array of three and of two",
            condition(three, &two),
        ),
    ];
    let mut wrong = Vec::new();
    for (label, expression) in met {
        let (claimed, given) = claimed_and_given(expression);
        if let Some(claimed @ Representative::Array(_)) = claimed {
            wrong.push(format!(
                "{label}: the walk claims {claimed}, Polars gives {given:?}"
            ));
        }
    }
    // The same width is an array, as Polars gives.
    for (label, expression) in [
        (
            "an array of two filled with an array of two",
            on(
                &two,
                vec![call(
                    "Expr.fill_null",
                    json!({ "value": column_argument(&two) }),
                )],
            ),
        ),
        ("a condition of two arrays of two", condition(&two, &two)),
        (
            "an array of three plus an array of three",
            on(
                three,
                vec![call("Expr.add", json!({ "other": column_argument(three) }))],
            ),
        ),
    ] {
        let (claimed, given) = claimed_and_given(expression);
        let expected = given
            .as_ref()
            .and_then(|dtype| Representative::of(&from_polars_dtype(dtype)));
        if !matches!(expected, Some(Representative::Array(_))) || claimed != expected {
            wrong.push(format!(
                "{label}: the walk claims {claimed:?}, Polars gives {given:?}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

// ---------------------------------------------------------------------------
// Receivers of two levels, which have no class

/// The inner dtypes under the second level.
const DEPTH_TWO_ELEMENTS: [Inner; 4] = [Inner::Null, Inner::Date, Inner::String, Inner::Int64];

/// The prefixes of the columns of two levels, where the outer one is an array or not.
const DEPTH_TWO_DTYPES: [(&str, bool); 4] = [
    ("two_list_", false),
    ("two_array_", false),
    ("two_struct_", false),
    ("two_alist_", true),
];

/// The name of the column of two levels of `prefix` over the element `element`.
fn depth_two_name(prefix: &str, element: Inner) -> String {
    format!("{prefix}{element:?}")
}

/// The columns of lists of lists, of lists of arrays, of lists of structs and of arrays of lists of
/// each inner dtype, where Polars builds them: a row holds one inner list, array or struct.
fn depth_two_columns() -> Vec<Column> {
    let mut columns = Vec::new();
    for element in DEPTH_TWO_ELEMENTS {
        let rows = |inner: &Series| {
            ListChunked::from_iter([
                Some(inner.slice((0_usize, 1))),
                None,
                Some(inner.slice((2_usize, 1))),
            ])
            .into_series()
        };
        let lists = nested(Representative::List(element), "");
        let arrays = nested(Representative::Array(element), "");
        let value = if element == Inner::Null {
            Series::new_null("x".into(), 1)
        } else {
            Series::new("x".into(), [1_i64])
                .cast(&polars_example_dtype(element.class()))
                .expect("an integer casts to the element")
        };
        let one_struct = StructChunked::from_series("".into(), 1, [value].iter())
            .expect("a struct")
            .into_series();
        let list_rows = rows(&lists);
        let built = [
            ("two_list_", Some(list_rows.clone())),
            ("two_array_", Some(rows(&arrays))),
            (
                "two_struct_",
                Some(
                    ListChunked::from_iter([Some(one_struct.clone()), None, Some(one_struct)])
                        .into_series(),
                ),
            ),
            (
                "two_alist_",
                list_rows
                    .cast(&DataType::Array(
                        Box::new(DataType::List(Box::new(polars_example_dtype(
                            element.class(),
                        )))),
                        1,
                    ))
                    .ok(),
            ),
        ];
        for (prefix, series) in built {
            if let Some(series) = series {
                columns.push(
                    series
                        .with_name(depth_two_name(prefix, element).into())
                        .into(),
                );
            }
        }
    }
    columns
}

/// Every method of an expression the test can call, and each with the arguments it needs: a null
/// and a `true` for each expression, and `Int64` for a dtype parameter.
fn every_method_called() -> Vec<(String, Value)> {
    let literal = |value: Option<bool>| {
        expression_from(
            call("polars.lit", json!({ "value": { "boolean": value } })),
            vec![],
        )
    };
    let mut all = Vec::new();
    for entry in dageist_catalog::entries()
        .iter()
        .filter(|entry| entry.applies() == dageist_catalog::Applies::Expression)
    {
        let id = entry.id().as_str();
        let needed: Vec<_> = entry
            .parameters()
            .iter()
            .filter(|parameter| parameter.is_needed())
            .collect();
        let supported = needed.iter().all(|parameter| {
            matches!(
                parameter.kind(),
                dageist_catalog::Kind::Expression(_) | dageist_catalog::Kind::Dtype
            )
        });
        if !supported {
            continue;
        }
        let variants: Vec<(&str, Option<bool>)> = if needed.is_empty() {
            vec![("", None)]
        } else {
            vec![(" null", None), (" true", Some(true))]
        };
        for (word, other) in variants {
            let mut arguments = serde_json::Map::new();
            for parameter in &needed {
                let value = match parameter.kind() {
                    dageist_catalog::Kind::Dtype => json!({ "dtype": "Int64" }),
                    // A constant body of `cumulative_eval` is asked of no group, as a pivot's
                    // aggregate is one, so its body is the last value of each prefix.
                    _ if parameter.body_gives() == dageist_catalog::BodyGives::ValuePerPrefix => {
                        expression_from(
                            call("polars.element", json!({})),
                            vec![call("Expr.last", json!({}))],
                        )
                    }
                    _ if parameter.shape() == dageist_catalog::Shape::Many => {
                        many(vec![literal(other)])
                    }
                    _ => literal(other),
                };
                arguments.insert(parameter.name().to_owned(), value);
            }
            all.push((format!("{id}{word}"), call(id, Value::Object(arguments))));
        }
    }
    all
}

/// A column of lists of lists, of lists of arrays or of arrays of lists has no class, so the walk
/// does not know the dtype of what follows `list.first` of it, and the calls after it were never
/// judged. A column of lists of structs has a class, and `list.first` of it gives a `Struct`.
/// Polars panics on some of the calls after each, as on `diff` of an array of `Null` and the mean
/// of an array of dates followed by `first`. None may be run. After the first panics
/// Polars answers some later expressions with an error where it would have panicked, so a failure
/// lists the expressions it saw and a fix is checked by asking again.
#[test]
fn no_receiver_of_two_levels_is_run_into_a_panic_of_polars() {
    let calls = every_method_called();
    let present = frame();
    let mut panicked: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut asked = 0;
    for (prefix, outer_is_array) in DEPTH_TWO_DTYPES {
        for element in DEPTH_TWO_ELEMENTS {
            let column = depth_two_name(prefix, element);
            if present.column(&column).is_err() {
                continue;
            }
            let namespace = if outer_is_array { "arr" } else { "list" };
            let mut roots: Vec<(String, Vec<Value>)> = vec![("alone".to_owned(), vec![])];
            for name in ["first", "last"] {
                roots.push((
                    format!("{namespace}.{name}"),
                    vec![call(&format!("Expr.{namespace}.{name}"), json!({}))],
                ));
            }
            for (root, before) in &roots {
                for (label, method) in &calls {
                    for (context, after) in [
                        (Context::Select, None),
                        (Context::Select, Some(call("Expr.first", json!({})))),
                        // A pivot's aggregate is a scalar of the values of a group.
                        (Context::PivotAggregate, Some(call("Expr.first", json!({})))),
                    ] {
                        // The first of the runs of any column panics where Polars streams, as the
                        // streaming engine runs `rle` with the fields of its struct in the other
                        // order (a Polars bug candidate, #292), which the grids of `value_reads`
                        // name for every class: it is no panic of a receiver of two levels.
                        if label == "Expr.rle" && after.is_some() {
                            continue;
                        }
                        asked += 1;
                        let mut methods = before.clone();
                        methods.push(method.clone());
                        methods.extend(after);
                        let (value, _) = step_of(context, &column, methods);
                        let Ok(document) =
                            Document::read(&document(vec![value]), TimeZonePolicy::Validate)
                        else {
                            continue;
                        };
                        let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            document.run_on(
                                &inputs(),
                                &working_rows(&frame()),
                                engine_context(&RequestContext::within(
                                    std::time::Duration::from_secs(3600),
                                )),
                            )
                        }));
                        if ran.is_err() {
                            panicked
                                .entry(format!("{root} then {label}"))
                                .or_default()
                                .push(format!("{column} in {context:?}"));
                        }
                    }
                }
            }
        }
    }
    assert!(
        panicked.is_empty(),
        "{} chains of {asked} reach a panic of Polars':\n{}",
        panicked.len(),
        panicked
            .iter()
            .take(40)
            .map(|(expression, columns)| format!("{expression}: {}", columns.join(", ")))
            .collect::<Vec<_>>()
            .join("\n")
    );
}

// ---------------------------------------------------------------------------
// Values of two levels, given as an argument

/// The names of the methods whose answer depends on the inner dtype of a list or an array.
const SENSITIVE_METHODS: [&str; 23] = [
    "Expr.add",
    "Expr.and_",
    "Expr.cast",
    "Expr.diff",
    "Expr.eq",
    "Expr.eq_missing",
    "Expr.fill_nan",
    "Expr.fill_null",
    "Expr.floordiv",
    "Expr.is_close",
    "Expr.is_in",
    "Expr.mod",
    "Expr.mul",
    "Expr.ne",
    "Expr.ne_missing",
    "Expr.or_",
    "Expr.replace",
    "Expr.replace_strict",
    "Expr.reverse",
    "Expr.search_sorted",
    "Expr.sub",
    "Expr.truediv",
    "Expr.xor",
];

/// The connected input that holds the column of two levels `column`, as a list of values.
fn input_of(column: &str) -> String {
    format!("in_{column}")
}

/// The connected inputs, and a list of values of each dtype of two levels beside them.
fn inputs_of_two_levels() -> Inputs {
    let mut inputs = inputs();
    let present = frame();
    for (prefix, _) in DEPTH_TWO_DTYPES {
        for element in DEPTH_TWO_ELEMENTS {
            let column = depth_two_name(prefix, element);
            if let Ok(values) = present.column(&column) {
                inputs
                    .add_list(
                        input_of(&column),
                        dageist_engine_contract::ListOrigin::Parameter,
                        fixture_engine()
                            .connected_column_from_native(values.as_materialized_series().clone()),
                    )
                    .expect("a name that is new");
            }
        }
    }
    inputs
}

/// Every method of an expression that takes one, each given `argument` as its expression: the one
/// it needs, or each it does not need by itself, with a dtype for a dtype parameter.
fn every_method_given(argument: &Value) -> Vec<(String, Value)> {
    let mut all = Vec::new();
    for entry in dageist_catalog::entries()
        .iter()
        .filter(|entry| entry.applies() == dageist_catalog::Applies::Expression)
    {
        let id = entry.id().as_str();
        let expressions: Vec<_> = entry
            .parameters()
            .iter()
            .filter(|parameter| matches!(parameter.kind(), dageist_catalog::Kind::Expression(_)))
            .collect();
        let needs_more = entry.parameters().iter().any(|parameter| {
            parameter.is_needed()
                && !matches!(
                    parameter.kind(),
                    dageist_catalog::Kind::Expression(_) | dageist_catalog::Kind::Dtype
                )
        });
        if expressions.is_empty() || needs_more {
            continue;
        }
        let needed: Vec<_> = expressions
            .iter()
            .filter(|parameter| parameter.is_needed())
            .collect();
        let sets: Vec<Vec<&dageist_catalog::Parameter>> = if needed.is_empty() {
            expressions
                .iter()
                .map(|parameter| vec![*parameter])
                .collect()
        } else {
            vec![needed.iter().map(|parameter| **parameter).collect()]
        };
        for set in sets {
            let mut arguments = serde_json::Map::new();
            for parameter in entry.parameters().iter().filter(|parameter| {
                parameter.is_needed() && matches!(parameter.kind(), dageist_catalog::Kind::Dtype)
            }) {
                arguments.insert(parameter.name().to_owned(), json!({ "dtype": "Int64" }));
            }
            for parameter in &set {
                let value = if parameter.shape() == dageist_catalog::Shape::Many {
                    many(vec![argument.clone()])
                } else {
                    argument.clone()
                };
                arguments.insert(parameter.name().to_owned(), value);
            }
            let names: Vec<_> = set.iter().map(|parameter| parameter.name()).collect();
            all.push((
                format!("{id}({})", names.join(", ")),
                call(id, Value::Object(arguments)),
            ));
        }
    }
    all
}

/// A value of two levels, or a list of structs, given as the argument of a method is not run into a
/// panic of Polars, and a method that depends on the inner dtype is not run with one the tables do
/// not judge: the dtype of an argument that has no class is not known to them, as it is not for a
/// receiver. The
/// argument is a column of lists of lists, of arrays, of structs or of arrays of lists, or one of
/// them taken a value of, or a connected input of one, given to every method that takes an
/// expression, after a column of integers, of `Null`, of dates, of strings and of lists.
#[test]
fn no_argument_of_two_levels_is_run_into_a_panic_of_polars() {
    let receivers = [
        "a".to_owned(),
        "n".to_owned(),
        "d".to_owned(),
        "g".to_owned(),
        column_of(Representative::List(Inner::Int64)),
    ];
    let present = frame();
    let mut arguments: Vec<(String, Value, bool)> = Vec::new();
    for (prefix, outer_is_array) in DEPTH_TWO_DTYPES {
        for element in DEPTH_TWO_ELEMENTS {
            let column = depth_two_name(prefix, element);
            if present.column(&column).is_err() {
                continue;
            }
            let namespace = if outer_is_array { "arr" } else { "list" };
            let has_no_class = present
                .column(&column)
                .is_ok_and(|held| Representative::of(&from_polars_dtype(held.dtype())).is_none());
            arguments.push((column.clone(), column_argument(&column), has_no_class));
            arguments.push((
                format!("{column} {namespace}.first"),
                col_then(
                    &column,
                    vec![call(&format!("Expr.{namespace}.first"), json!({}))],
                ),
                false,
            ));
            arguments.push((
                format!("connected {column}"),
                expression_from(json!({ "input": input_of(&column) }), vec![]),
                has_no_class,
            ));
        }
    }
    let mut panicked: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut accepted: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut asked = 0;
    for (label, argument, has_no_class) in &arguments {
        let calls = every_method_given(argument);
        for receiver in &receivers {
            for (what, method) in &calls {
                let sensitive = SENSITIVE_METHODS.iter().any(|name| what.starts_with(name));
                for context in [Context::Select, Context::PivotAggregate] {
                    if context == Context::PivotAggregate && !sensitive {
                        continue;
                    }
                    asked += 1;
                    let methods = if context == Context::PivotAggregate {
                        vec![method.clone(), call("Expr.first", json!({}))]
                    } else {
                        vec![method.clone()]
                    };
                    let (value, _) = step_of(context, receiver, methods);
                    let Ok(document) =
                        Document::read(&document(vec![value]), TimeZonePolicy::Validate)
                    else {
                        continue;
                    };
                    let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        document.run_on(
                            &inputs_of_two_levels(),
                            &working_rows(&frame()),
                            engine_context(&RequestContext::within(
                                std::time::Duration::from_secs(3600),
                            )),
                        )
                    }));
                    let key = format!("{what} given {label}");
                    match ran {
                        Err(_) => panicked
                            .entry(key)
                            .or_default()
                            .push(format!("{receiver} in {context:?}")),
                        Ok(Ok(report))
                            // `is_in` is looked up in a collection of lists, which Polars accepts
                            // or refuses and does not panic on, as this test shows: the engine
                            // leaves such a collection to it.
                            if sensitive
                                && *has_no_class
                                && !what.starts_with("Expr.is_in")
                                && polars_says(&report) == Said::Accepts =>
                        {
                            accepted
                                .entry(key)
                                .or_default()
                                .push(format!("{receiver} in {context:?}"));
                        }
                        Ok(_) => {}
                    }
                }
            }
        }
    }
    let list = |found: &BTreeMap<String, Vec<String>>| {
        found
            .iter()
            .take(40)
            .map(|(expression, contexts)| format!("{expression}: {}", contexts.join(", ")))
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert!(
        panicked.is_empty() && accepted.is_empty(),
        "{} chains of {asked} reach a panic of Polars':\n{}\n{} are run with an argument the tables \
         do not judge:\n{}",
        panicked.len(),
        list(&panicked),
        accepted.len(),
        list(&accepted)
    );
}

// ---------------------------------------------------------------------------
// A refused call of lists or arrays is not built

/// The expression `when(g is not) .then(inner) .otherwise(inner) is null` as the second predicate
/// of a condition whose values are strings without the suffix an array holds, where the shared
/// `inner` is a call that Polars refuses and that its optimizer then derives the schema of again.
fn a_condition_that_holds_twice(inner: &Value, array: &str) -> Value {
    let value = || {
        expression_from(
            col_call("g"),
            vec![call(
                "Expr.str.strip_suffix",
                json!({ "suffix": column_argument(array) }),
            )],
        )
    };
    let held = expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![expression_from(
                col_call("g"),
                vec![call("Expr.not_", json!({}))],
            )]) }),
        ),
        vec![
            call("When.then", json!({ "statement": inner.clone() })),
            call("Then.otherwise", json!({ "statement": inner.clone() })),
            call("Expr.is_null", json!({})),
        ],
    );
    expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![column_argument("f")]) }),
        ),
        vec![
            call("When.then", json!({ "statement": value() })),
            call("Then.when", json!({ "predicates": many(vec![held]) })),
            call("ChainedWhen.then", json!({ "statement": value() })),
            call("ChainedThen.otherwise", json!({ "statement": value() })),
        ],
    )
}

/// A call of the `list` or the `arr` namespace that the tables refuse, and a call after a list or
/// an array class that they refuse, is not built, so what Polars does with the plan is not asked:
/// it resolves the schema of a condition without the call that is shared by both of its branches
/// and accepts it, and its optimizer then panics on the plan, as it does of a `list` method given
/// an array. Every method, of every class, is shared so by a condition after a column, and after
/// a scalar taken of a column of two levels, which the tables lose the dtype of.
#[test]
fn a_refused_call_of_lists_or_arrays_is_not_run_into_a_panic_of_polars() {
    let array = column_of(Representative::Array(Inner::String));
    let mut roots: Vec<(String, Vec<Value>)> = Vec::new();
    for class in Representative::ALL
        .into_iter()
        .filter(|class| class.is_nested())
    {
        roots.push((column_of(class), Vec::new()));
    }
    for (prefix, outer_is_array) in DEPTH_TWO_DTYPES {
        let namespace = if outer_is_array { "arr" } else { "list" };
        for element in [Inner::Null, Inner::String] {
            roots.push((
                depth_two_name(prefix, element),
                vec![call(&format!("Expr.{namespace}.first"), json!({}))],
            ));
        }
    }
    let mut panicked: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    let mut asked = 0;
    for (column, before) in &roots {
        for (namespace, name, arguments) in methods() {
            let mut methods = before.clone();
            methods.push(call(&format!("Expr.{namespace}.{name}"), arguments.clone()));
            let inner = expression_from(col_call(column), methods);
            let held = a_condition_that_holds_twice(&inner, &array);
            let value = step(
                "s",
                "LazyFrame.select",
                json!({ "exprs": many(vec![held]) }),
            );
            let Ok(read) = Document::read(&document(vec![value]), TimeZonePolicy::Validate) else {
                continue;
            };
            asked += 1;
            let label = format!("{column} {before:?} {namespace}.{name} {arguments}");
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                read.run_on(
                    &inputs(),
                    &working_rows(&frame()),
                    engine_context(&RequestContext::within(std::time::Duration::from_secs(
                        3600,
                    ))),
                )
            }))
            .is_err()
            {
                panicked.entry(label.clone()).or_default().push("run_on");
            }
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                read.rows(
                    &inputs(),
                    &working_rows(&frame()),
                    &StepId::new("s").expect("an identifier"),
                    10,
                    engine_context(&RequestContext::within(std::time::Duration::from_secs(
                        3600,
                    ))),
                )
            }))
            .is_err()
            {
                panicked.entry(label).or_default().push("rows");
            }
        }
    }
    assert!(
        panicked.is_empty(),
        "{} of {asked} documents reach a panic of Polars':\n{}",
        panicked.len(),
        panicked
            .iter()
            .take(40)
            .map(|(label, paths)| format!("{label}: {}", paths.join(", ")))
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// A call that Polars refuses after a list or an array is not run into a panic where both branches
/// of a condition share it, whatever it is given: one that is given no argument, one that is given
/// an expression, as a sum with a column that no list takes, and one that is given a column of a
/// dtype that no list takes. Every call that needs no argument, the few that take one, and every
/// method outside the two namespaces that needs expressions alone, given each of an integer, a
/// string, a Boolean, a list of integers, a list of nulls, an array of strings and an array of
/// three, are shared so after each class of a list or an array, and after a value taken of a column
/// of two levels.
#[test]
fn a_refused_call_after_a_list_or_an_array_is_not_run_into_a_panic_of_polars() {
    let array = column_of(Representative::Array(Inner::String));
    let mut roots: Vec<(String, Vec<Value>)> = Vec::new();
    for class in Representative::ALL
        .into_iter()
        .filter(|class| class.is_nested())
    {
        roots.push((column_of(class), Vec::new()));
    }
    for (prefix, outer_is_array) in DEPTH_TWO_DTYPES {
        let namespace = if outer_is_array { "arr" } else { "list" };
        for element in [Inner::Null, Inner::String, Inner::Date] {
            roots.push((
                depth_two_name(prefix, element),
                vec![call(&format!("Expr.{namespace}.first"), json!({}))],
            ));
        }
    }
    let arguments = [
        "a".to_owned(),
        "g".to_owned(),
        "f".to_owned(),
        column_of(Representative::List(Inner::Int64)),
        column_of(Representative::List(Inner::Null)),
        array.clone(),
        WIDE.to_owned(),
    ];
    let mut methods: Vec<(String, Value)> = followers();
    methods.extend([
        (
            "str.len_chars".to_owned(),
            call("Expr.str.len_chars", json!({})),
        ),
        ("dt.year".to_owned(), call("Expr.dt.year", json!({}))),
    ]);
    for entry in dageist_catalog::entries().iter().filter(|entry| {
        entry.applies() == dageist_catalog::Applies::Expression
            && !entry.id().as_str().starts_with("Expr.list.")
            && !entry.id().as_str().starts_with("Expr.arr.")
    }) {
        let needed: Vec<_> = entry
            .parameters()
            .iter()
            .filter(|parameter| parameter.is_needed())
            .collect();
        if needed.is_empty()
            || !needed
                .iter()
                .all(|parameter| matches!(parameter.kind(), dageist_catalog::Kind::Expression(_)))
        {
            continue;
        }
        for column in &arguments {
            let mut given = serde_json::Map::new();
            for parameter in &needed {
                let value = if parameter.shape() == dageist_catalog::Shape::Many {
                    many(vec![column_argument(column)])
                } else {
                    column_argument(column)
                };
                given.insert(parameter.name().to_owned(), value);
            }
            methods.push((
                format!("{} given {column}", entry.id().as_str()),
                call(entry.id().as_str(), Value::Object(given)),
            ));
        }
    }
    let mut found = Vec::new();
    let mut asked = 0;
    for (column, before) in &roots {
        for (label, method) in &methods {
            let mut chained = before.clone();
            chained.push(method.clone());
            let inner = expression_from(col_call(column), chained);
            let held = a_condition_that_holds_twice(&inner, &array);
            let value = step(
                "s",
                "LazyFrame.select",
                json!({ "exprs": many(vec![held]) }),
            );
            let Ok(read) = Document::read(&document(vec![value]), TimeZonePolicy::Validate) else {
                continue;
            };
            asked += 1;
            let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                read.run_on(
                    &inputs(),
                    &working_rows(&frame()),
                    engine_context(&RequestContext::within(std::time::Duration::from_secs(
                        3600,
                    ))),
                )
            }));
            if ran.is_err() {
                found.push(format!("{column} {before:?} then {label}"));
            }
        }
    }
    assert!(
        found.is_empty(),
        "{} of {asked} documents reach a panic of Polars':\n{}",
        found.len(),
        found
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// A step that holds a refused method of lists or arrays is not built, and says what the walk says
/// of it: where the call stands and the words that refuse it, as a step that Polars refused would,
/// beside the walk's own refusal.
#[test]
fn a_refused_method_of_lists_is_reported_at_its_location_with_the_words_of_the_walk() {
    let column = column_of(Representative::Array(Inner::Int64));
    let (value, path) = step_of(
        Context::Select,
        &column,
        vec![call("Expr.list.max", json!({}))],
    );
    let read =
        Document::read(&document(vec![value]), TimeZonePolicy::Validate).expect("a document");
    let report = read
        .run_on(
            &inputs(),
            &working_rows(&frame()),
            engine_context(&RequestContext::within(std::time::Duration::from_secs(
                3600,
            ))),
        )
        .expect("a schema");
    let step = &report.steps()[0];
    let walked = step.walk().refusal().expect("the walk refuses it");
    let Outcome::Refused(refusal) = step.outcome() else {
        panic!("the step is refused: {:?}", step.outcome());
    };
    let RunCause::NotAllowed(said) = refusal.cause() else {
        panic!("the step is refused by the walk: {}", refusal.cause());
    };
    let mut at = path;
    at.push(Segment::Method(0));
    assert_eq!(refusal.location().path(), at);
    assert_eq!(walked.location().path(), at);
    assert_eq!(said.reason(), walked.refusal().reason());
    assert!(
        said.reason().contains("expected List data type"),
        "{}",
        said.reason()
    );
}

/// What refuses the step that holds `methods` on `column` where it runs, by the name of the rule,
/// or `None` where it runs.
fn refused_where_it_runs(column: &str, methods: Vec<Value>) -> Option<String> {
    let (value, _) = step_of(Context::Select, column, methods);
    refused_where_they_run(vec![value])
}

/// The report of `steps` on the frame.
fn ran(steps: Vec<Value>) -> Report {
    let read = Document::read(&document(steps), TimeZonePolicy::Validate).expect("a document");
    read.run_on(
        &inputs(),
        &working_rows(&frame()),
        engine_context(&RequestContext::within(std::time::Duration::from_secs(
            3600,
        ))),
    )
    .expect("a schema")
}

/// What refuses the last of `steps` where they run, by the name of the rule, or `None` where it
/// runs.
fn refused_where_they_run(steps: Vec<Value>) -> Option<String> {
    let report = ran(steps);
    match report.steps().last().expect("a step").outcome() {
        Outcome::Refused(refusal) => Some(match refusal.cause() {
            RunCause::NotAllowed(said) => match said.source() {
                dageist_engine_contract::RefusalSource::Rule(rule) => rule.name().to_owned(),
                other => format!("{other:?}"),
            },
            other => other.to_string(),
        }),
        _ => None,
    }
}

/// A `select` of `expression`.
fn selected(expression: Value) -> Value {
    step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression]) }),
    )
}

/// The lists of structs of one integer field where `f` is true and the list of integers where it
/// is not, followed by `methods`: the walk does not say the dtype of a condition of a list of
/// structs and of integers, which Polars gives as a list of the structs.
fn lost(methods: Vec<Value>) -> Value {
    let mut calls = vec![
        call(
            "When.then",
            json!({ "statement": column_argument(ONE_FIELD) }),
        ),
        call(
            "Then.otherwise",
            json!({ "statement": column_argument(&column_of(Representative::List(Inner::Int64))) }),
        ),
    ];
    calls.extend(methods);
    expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![column_argument("f")]) }),
        ),
        calls,
    )
}

/// A set of two lists whose elements Polars makes a struct of one field panics, and the walk
/// carries the field, so the list of integers beside the list of structs is refused, on either
/// side, as `element-dtype-is-implemented`, and the list of integers beside itself is run.
#[test]
fn a_set_of_a_list_of_integers_and_a_list_of_one_field_structs_is_refused_where_it_runs() {
    let integers = column_of(Representative::List(Inner::Int64));
    let run_set = |receiver: &str, other: &str| {
        refused_where_it_runs(
            receiver,
            vec![call(
                "Expr.list.set_union",
                json!({ "other": column_argument(other) }),
            )],
        )
    };
    for (receiver, other) in [
        (integers.as_str(), ONE_FIELD),
        (ONE_FIELD, integers.as_str()),
    ] {
        assert_eq!(
            run_set(receiver, other).as_deref(),
            Some("element-dtype-is-implemented"),
            "{receiver} beside {other}"
        );
    }
    assert_eq!(
        run_set(&integers, &integers),
        None,
        "two lists of integers are run"
    );
}

/// The walk cannot tell what a call gives of lists of structs beside `Struct` values of other
/// fields, or beside two values of other dtypes, so the run refuses it before Polars is asked, as
/// `nested-structs-share-fields`: Polars errs on some of it, panics on some and gives another
/// dtype than it plans for some. A method, and a function at the root of an expression, are
/// judged so. The lists of structs of one set of fields are run.
#[test]
fn a_call_on_lists_of_structs_that_the_walk_cannot_tell_is_refused_where_it_runs() {
    let append = |other: &str| {
        vec![call(
            "Expr.append",
            json!({ "other": column_argument(other) }),
        )]
    };
    assert_eq!(
        refused_where_it_runs(ONE_FIELD, append(ONE_DATE_FIELD)).as_deref(),
        Some("nested-structs-share-fields")
    );
    assert_eq!(refused_where_it_runs(ONE_FIELD, append(ONE_FIELD)), None);
    // Polars panics where it joins a `List` of `Struct`, a `String` and a `Binary`.
    let joined = selected(expression_from(
        call(
            "polars.concat_list",
            json!({
                "exprs": column_argument(ONE_FIELD),
                "more_exprs": many(vec![column_argument("g"), column_argument("bytes")]),
            }),
        ),
        Vec::new(),
    ));
    assert_eq!(
        refused_where_they_run(vec![joined]).as_deref(),
        Some("nested-structs-share-fields")
    );
    // No line of the tables refuses the `String`s, each of which they join with the list.
    let strings = vec![call(
        "Expr.list.concat",
        json!({ "other": many(vec![column_argument("g"), column_argument("g")]) }),
    )];
    assert_eq!(
        refused_where_it_runs(ONE_FIELD, strings).as_deref(),
        Some("nested-structs-share-fields")
    );
}

/// A cast of a `List` of `Struct` casts each field in the place of the `Struct`, which the walk
/// refuses, after a column and after what a call makes.
#[test]
fn a_cast_of_a_list_of_structs_is_refused_where_it_runs() {
    let cast = |dtype: &str| call("Expr.cast", json!({ "dtype": { "dtype": dtype } }));
    for column in [ONE_FIELD, ONE_DATE_FIELD] {
        assert_eq!(
            refused_where_it_runs(column, vec![cast("List(Int64)")]).as_deref(),
            Some("cast-gives-the-named-dtype")
        );
        assert_eq!(
            refused_where_it_runs(
                column,
                vec![
                    call("Expr.list.first", json!({})),
                    call("Expr.implode", json!({})),
                    cast("List(Int64)")
                ]
            )
            .as_deref(),
            Some("cast-gives-the-named-dtype")
        );
    }
    assert_eq!(
        refused_where_it_runs(ONE_FIELD, vec![cast("List(String)")]),
        None
    );
}

/// Where the walk does not say the dtype of a value that is cast, the run reads it before Polars
/// casts it: the value that `cast` follows and the `new` of `replace_strict`. A `cast` of a table
/// reads the schema that the run gives the walk of its step, so the walk judges it.
#[test]
fn a_cast_of_a_list_of_structs_that_the_walk_does_not_say_is_refused_where_it_runs() {
    let cast = |dtype: &str| call("Expr.cast", json!({ "dtype": { "dtype": dtype } }));
    let followed = selected(lost(vec![cast("List(Int64)")]));
    let replaced = selected(expression_from(
        col_call("a"),
        vec![call(
            "Expr.replace_strict",
            json!({
                "old": integer_literal(1),
                "new": lost(vec![call("Expr.first", json!({}))]),
                "return_dtype": { "dtype": "List(Int64)" },
            }),
        )],
    ));
    // After an unnest of a condition of two `Struct`s of other fields, the walk of the document
    // alone does not say the columns of the table.
    let held = |column: &str| {
        expression_from(
            call(
                "polars.struct",
                json!({ "exprs": many(vec![column_argument(column)]) }),
            ),
            Vec::new(),
        )
    };
    let table = vec![
        step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![
                column_argument(ONE_FIELD),
                expression_from(
                    call(
                        "polars.when",
                        json!({ "predicates": many(vec![column_argument("f")]) }),
                    ),
                    vec![
                        call("When.then", json!({ "statement": held("a") })),
                        call("Then.otherwise", json!({ "statement": held("g") })),
                    ],
                ),
            ]) }),
        ),
        step(
            "u",
            "LazyFrame.unnest",
            json!({ "columns": { "columns": ["a"] } }),
        ),
        step(
            "t",
            "LazyFrame.cast",
            json!({ "dtypes": { "pairs": [[
                { "columns": [ONE_FIELD] },
                { "dtype": "List(Int64)" },
            ]] } }),
        ),
    ];
    assert_eq!(
        refused_where_they_run(table).as_deref(),
        Some("cast-gives-the-named-dtype")
    );
    for steps in [vec![followed], vec![replaced]] {
        let report = ran(steps.clone());
        let walk = report.steps().last().expect("a step").walk();
        assert_eq!(walk.refusal(), None, "the run refuses it, not the walk");
        assert_eq!(
            refused_where_they_run(steps).as_deref(),
            Some("cast-gives-the-named-dtype")
        );
    }
}

#[test]
fn the_walk_names_the_classes_of_the_native_columns_by_the_tables() {
    // The frame holds a column of each class, and a column of lists of lists, which has none.
    let classes: BTreeMap<String, Option<Representative>> = frame()
        .schema()
        .iter()
        .map(|(name, dtype)| {
            (
                name.to_string(),
                Representative::of(&from_polars_dtype(dtype)),
            )
        })
        .collect();
    for class in Representative::ALL
        .into_iter()
        .filter(|class| class.is_nested())
    {
        assert_eq!(classes[&column_of(class)], Some(class));
    }
    for beyond in BEYOND {
        assert_eq!(classes[beyond], None, "{beyond} is beyond one level");
    }
}

/// The walk tells nothing of `element()` where a pivot takes its values from a column of lists of
/// lists, which has no class, or from no one column. The run holds each call after it to the dtype
/// of those values, which it reads before Polars builds the call: `list.diff` depends on the inner
/// dtype, which the tables do not measure for a list of lists.
#[test]
fn a_call_after_element_is_refused_by_the_dtype_of_the_values_the_pivot_takes() {
    assert_diff_of_element_is_refused(pivot_of_g(Some(&["deep_list"])), &frame());
}

/// The call is judged for each value column: the list of integers, which the table holds before
/// the list of lists, takes `list.diff`.
#[test]
fn a_call_after_element_is_refused_by_the_dtype_of_the_second_of_two_value_columns() {
    let lists = column_of(Representative::List(Inner::Int64));
    assert_diff_of_element_is_refused(pivot_of_g(Some(&[&lists, "deep_list"])), &frame());
}

/// Where `values` is omitted, the pivot takes its values from each column that `on` and `index` do
/// not name, which here is the list of lists alone.
#[test]
fn a_call_after_element_is_refused_by_the_dtype_of_the_values_of_a_pivot_that_names_none() {
    let table = frame()
        .select(["g", "k", "deep_list"])
        .expect("columns of the table");
    assert_diff_of_element_is_refused(pivot_of_g(None), &table);
}

/// The walk tells nothing of `element()` where a pivot takes its values from two columns of two
/// dtypes. The run holds a slice of it to each of them: an `Array` of dates is not sliced with
/// `as_array`, which the tables, asked of the dtypes they measured, do not say.
#[test]
fn a_slice_of_element_as_an_array_is_refused_by_the_dtype_of_an_array_of_dates() {
    let integers = column_of(Representative::Array(Inner::Int64));
    let dates = column_of(Representative::Array(Inner::Date));
    let slice = call(
        "Expr.arr.head",
        json!({ "n": integer_literal(1), "as_array": { "boolean": true } }),
    );
    let report = Document::read(
        &document(vec![pivot_of_g_by(Some(&[&integers, &dates]), slice)]),
        TimeZonePolicy::Validate,
    )
    .expect("a document")
    .run_on(
        &inputs(),
        &working_rows(&frame()),
        engine_context(&RequestContext::within(std::time::Duration::from_secs(
            3600,
        ))),
    )
    .expect("the table has a schema");
    assert_eq!(report.steps()[0].walk().refusal(), None);
    let Outcome::Refused(refusal) = report.steps()[0].outcome() else {
        panic!("not refused: {:?}", report.steps()[0].outcome());
    };
    let RunCause::NotAllowed(not_allowed) = refusal.cause() else {
        panic!("not a rule: {refusal}");
    };
    assert_eq!(
        not_allowed.source(),
        RefusalSource::Rule(Rule::ArrayCutKeepsItsDtype)
    );
}

#[test]
fn an_interpolate_of_element_is_refused_by_the_dtype_of_an_array_of_dates() {
    let integers = column_of(Representative::Array(Inner::Int64));
    let dates = column_of(Representative::Array(Inner::Date));
    let report = Document::read(
        &document(vec![pivot_of_g_by(
            Some(&[&integers, &dates]),
            call("Expr.interpolate", json!({})),
        )]),
        TimeZonePolicy::Validate,
    )
    .expect("a document")
    .run_on(
        &inputs(),
        &working_rows(&frame()),
        engine_context(&RequestContext::within(std::time::Duration::from_secs(
            3600,
        ))),
    )
    .expect("the table has a schema");
    assert_eq!(report.steps()[0].walk().refusal(), None);
    let Outcome::Refused(refusal) = report.steps()[0].outcome() else {
        panic!("not refused: {:?}", report.steps()[0].outcome());
    };
    let RunCause::NotAllowed(not_allowed) = refusal.cause() else {
        panic!("not a rule: {refusal}");
    };
    let RefusalSource::Rule(rule) = not_allowed.source() else {
        panic!("not a rule: {not_allowed:?}");
    };
    assert_eq!(rule.name(), "array-interpolate-keeps-its-dtype");
}

/// The pivot of `g` by `k` whose aggregate is `element().list.diff().first()`, with `values` where
/// it names them.
fn pivot_of_g(values: Option<&[&str]>) -> Value {
    pivot_of_g_by(values, call("Expr.list.diff", json!({})))
}

/// The pivot of `g` by `k` whose aggregate is `element().<method>.first()`, with `values` where it
/// names them.
fn pivot_of_g_by(values: Option<&[&str]>, method: Value) -> Value {
    let aggregate = expression_from(
        call("polars.element", json!({})),
        vec![method, call("Expr.first", json!({}))],
    );
    let mut arguments = json!({
        "on": { "columns": ["g"] },
        "on_columns": { "table": "on_g" },
        "index": { "columns": ["k"] },
        "aggregate_function": aggregate,
    });
    if let Some(values) = values {
        arguments["values"] = json!({ "columns": values });
    }
    step("s", "LazyFrame.pivot", arguments)
}

/// Runs the pivot `held` on `table`, where the walk refuses nothing and the run refuses
/// `list.diff` by the rule that the tables are not measured on the dtype of its receiver.
fn assert_diff_of_element_is_refused(held: Value, table: &DataFrame) {
    let report = Document::read(&document(vec![held]), TimeZonePolicy::Validate)
        .expect("a document")
        .run_on(
            &inputs(),
            &working_rows(table),
            engine_context(&RequestContext::within(std::time::Duration::from_secs(
                3600,
            ))),
        )
        .expect("the table has a schema");
    assert_eq!(report.steps()[0].walk().refusal(), None);
    let Outcome::Refused(refusal) = report.steps()[0].outcome() else {
        panic!("not refused: {:?}", report.steps()[0].outcome());
    };
    assert_eq!(
        refusal.location().path(),
        [
            Segment::Parameter("aggregate_function".to_owned()),
            Segment::Method(0)
        ]
    );
    let RunCause::NotAllowed(not_allowed) = refusal.cause() else {
        panic!("not a rule: {refusal}");
    };
    assert_eq!(
        not_allowed.source(),
        RefusalSource::Rule(Rule::ElementDtypeIsMeasured)
    );
}

#[test]
fn a_run_reads_the_element_after_a_body_in_a_body_as_its_own_list_gives_it() {
    // The inner body reads the strings that the element is cast to, and the element added after
    // it is an `Int64` again.
    let element = || expression_from(call("polars.element", json!({})), Vec::new());
    let held = expression_from(
        call("polars.element", json!({})),
        vec![
            call("Expr.cast", json!({ "dtype": { "dtype": "String" } })),
            call("Expr.implode", json!({})),
            call("Expr.list.eval", json!({ "expr": element() })),
            call("Expr.list.len", json!({})),
            call("Expr.add", json!({ "other": element() })),
        ],
    );
    let listed = expression_from(
        call(
            "polars.lit",
            json!({ "value": { "list": [{ "integer": 1 }] } }),
        ),
        vec![call("Expr.list.eval", json!({ "expr": held }))],
    );
    let written = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![listed]) }),
    )]);
    let report = Document::read(&written, TimeZonePolicy::Validate)
        .expect("a document")
        .run_on(
            &Inputs::new(),
            &working_rows(&df!("a" => [1_i64]).expect("a table")),
            engine_context(&RequestContext::within(std::time::Duration::from_secs(
                3600,
            ))),
        )
        .expect("the documents have a schema");
    let added = report.steps()[0]
        .expressions()
        .iter()
        .find(|traced| {
            matches!(
                traced.location().path().last(),
                Some(Segment::Parameter(name)) if name == "other"
            )
        })
        .expect("the element that is added");
    assert!(
        matches!(added.root(), Resolution::Dtype(dtype) if *dtype == Dtype::Int64),
        "{added:?}"
    );
}

#[test]
fn a_run_takes_a_body_that_reads_a_column_after_a_connected_list_value_in_a_group() {
    // A connected value is a literal to Polars, as `pl.lit` of it is.
    let element = Scalar::new(Dtype::Int64, ScalarValue::Integer(1)).expect("an element");
    let value = Scalar::new(
        Dtype::List(Box::new(Dtype::Int64)),
        ScalarValue::List(vec![element]),
    )
    .expect("a value");
    let mut inputs = Inputs::new();
    inputs.add_parameter("v", value).expect("a connected value");
    let held = expression_from(
        call("polars.element", json!({})),
        vec![call("Expr.add", json!({ "other": column_argument("a") }))],
    );
    let item = json!({ "expression": {
        "root": { "input": "v" },
        "methods": [call("Expr.list.eval", json!({ "expr": held }))],
    } });
    for over in [false, true] {
        let written = document(vec![if over {
            let mut item = item.clone();
            item["expression"]["methods"]
                .as_array_mut()
                .expect("the methods")
                .push(call(
                    "Expr.over",
                    json!({ "partition_by": many(vec![column_argument("a")]) }),
                ));
            step(
                "s",
                "LazyFrame.select",
                json!({ "exprs": many(vec![item]) }),
            )
        } else {
            grouping(
                "s",
                json!({ "by": many(vec![column_argument("a")]) }),
                vec![call(
                    "LazyGroupBy.agg",
                    json!({ "aggs": many(vec![item.clone()]) }),
                )],
            )
        }]);
        let report = Document::read(&written, TimeZonePolicy::Validate)
            .expect("a document")
            .run_on(
                &inputs,
                &working_rows(&df!("a" => [1_i64, 1, 2]).expect("a table")),
                engine_context(&RequestContext::within(std::time::Duration::from_secs(
                    3600,
                ))),
            )
            .expect("the documents have a schema");
        assert!(
            matches!(report.steps()[0].outcome(), Outcome::Valid { .. }),
            "{:?}",
            report.steps()[0].outcome()
        );
    }
}

/// The walk cannot tell arithmetic on a `Struct`, and it may not know the dtype of a field of one:
/// of a value of no class that it does not follow exactly, of a `Decimal` of unknown precision
/// (#425) and of a `Struct` whose fields it does not know. Beside a null Polars panics on some of
/// these and gives another dtype than it plans for others, so the run judges them by the dtypes
/// that Polars resolves, as `struct-arithmetic-needs-numbers`, and runs the others.
#[test]
fn arithmetic_of_a_struct_of_unknown_dtypes_beside_a_null_is_judged_where_it_runs() {
    let nothing = || {
        expression_from(
            call("polars.lit", json!({ "value": { "boolean": null } })),
            Vec::new(),
        )
    };
    let structs = |column: &str, methods: Vec<Value>| {
        let mut calls = methods;
        calls.push(call("Expr.alias", json!({ "name": { "string": "x" } })));
        expression_from(
            call(
                "polars.struct",
                json!({ "exprs": many(vec![expression_from(col_call(column), calls)]) }),
            ),
            Vec::new(),
        )
    };
    // A struct of `a` with the field `x` of an array of arrays of `column`, which has no class.
    let reshaped = |column: &str, entry: &str| {
        let dimensions = many([-1, 1, 1].map(|size| json!({ "integer": size })).to_vec());
        let item = col_then(
            column,
            vec![
                call("Expr.reshape", json!({ "dimensions": dimensions })),
                call("Expr.first", json!({})),
                call("Expr.alias", json!({ "name": { "string": "x" } })),
            ],
        );
        let mut held = structs("a", Vec::new());
        held["expression"]["methods"] = json!([call(entry, json!({ "exprs": many(vec![item]) }))]);
        held
    };
    let of_one_of_two = |first: &str, second: &str| {
        expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![column_argument("f")]) }),
            ),
            vec![
                call(
                    "When.then",
                    json!({ "statement": structs(first, Vec::new()) }),
                ),
                call(
                    "Then.otherwise",
                    json!({ "statement": structs(second, Vec::new()) }),
                ),
            ],
        )
    };
    let beside_a_null = |mut held: Value, operator: &str| {
        held["expression"]["methods"]
            .as_array_mut()
            .expect("the methods")
            .push(call(operator, json!({ "other": nothing() })));
        refused_where_they_run(vec![selected(held)])
    };
    let sorted = || vec![call("Expr.sort", json!({}))];
    for (label, held, operator) in [
        (
            "a Boolean",
            reshaped("f", "Expr.struct.with_fields"),
            "Expr.add",
        ),
        (
            "a Boolean of eval",
            reshaped("f", "Expr.struct.eval"),
            "Expr.add",
        ),
        (
            "a Null",
            reshaped("n", "Expr.struct.with_fields"),
            "Expr.sub",
        ),
        (
            "a narrow Decimal",
            structs(NARROW_DECIMAL, sorted()),
            "Expr.add",
        ),
        ("unknown fields", of_one_of_two("f", "n"), "Expr.add"),
        (
            "unknown fields of numbers",
            of_one_of_two("a", NARROW_DECIMAL),
            "Expr.truediv",
        ),
    ] {
        assert_eq!(
            beside_a_null(held, operator).as_deref(),
            Some("struct-arithmetic-needs-numbers"),
            "{label}"
        );
    }
    // The null before the struct.
    let mut after_a_null = nothing();
    after_a_null["expression"]["methods"] = json!([call(
        "Expr.add",
        json!({ "other": reshaped("f", "Expr.struct.with_fields") })
    )]);
    assert_eq!(
        refused_where_they_run(vec![selected(after_a_null)]).as_deref(),
        Some("struct-arithmetic-needs-numbers")
    );
    for (label, held) in [
        ("an Int64", reshaped("a", "Expr.struct.with_fields")),
        ("a wide Decimal", structs(WIDE_DECIMAL, sorted())),
    ] {
        assert_eq!(beside_a_null(held, "Expr.add"), None, "{label}");
    }
}

/// The items of `struct.with_fields` and of `struct.eval` that follow several `Struct` columns are
/// judged over the `Struct` of each, of one dtype or of several, as after one.
#[test]
fn a_struct_body_after_several_columns_is_judged_where_it_runs() {
    let nothing = || {
        expression_from(
            call("polars.lit", json!({ "value": { "boolean": null } })),
            Vec::new(),
        )
    };
    // `column` through `methods`, in a `Struct` of the field `x`, beside a null by `operator`.
    let beside_a_null = |column: &str, methods: Vec<Value>, operator: &str| {
        let mut calls = methods;
        calls.push(call("Expr.alias", json!({ "name": { "string": "x" } })));
        expression_from(
            call(
                "polars.struct",
                json!({ "exprs": many(vec![expression_from(col_call(column), calls)]) }),
            ),
            vec![
                call(operator, json!({ "other": nothing() })),
                call("Expr.alias", json!({ "name": { "string": "z" } })),
            ],
        )
    };
    // A value that joins a `List` of `Struct`, a `String` and a `Binary`, on which Polars panics.
    let joined = || {
        expression_from(
            call(
                "polars.concat_list",
                json!({
                    "exprs": column_argument(ONE_FIELD),
                    "more_exprs": many(vec![column_argument("g"), column_argument("bytes")]),
                }),
            ),
            vec![call("Expr.alias", json!({ "name": { "string": "z" } }))],
        )
    };
    let dimensions = || many([-1, 1, 1].map(|size| json!({ "integer": size })).to_vec());
    let reshaped = || {
        vec![
            call("Expr.reshape", json!({ "dimensions": dimensions() })),
            call("Expr.first", json!({})),
        ]
    };
    let sorted = || vec![call("Expr.sort", json!({}))];
    let after = |columns: &[&str], entry: &str, item: Value| {
        let more: Vec<Value> = columns[1..]
            .iter()
            .map(|name| json!({ "columns": [name] }))
            .collect();
        selected(expression_from(
            call(
                "polars.col",
                json!({ "name": { "columns": [columns[0]] }, "more_names": many(more) }),
            ),
            vec![call(entry, json!({ "exprs": many(vec![item]) }))],
        ))
    };
    for columns in [&[FIRST, SECOND][..], &[FIRST, OTHER][..]] {
        for entry in ["Expr.struct.with_fields", "Expr.struct.eval"] {
            for (label, item, rule) in [
                (
                    "a narrow Decimal",
                    beside_a_null(NARROW_DECIMAL, sorted(), "Expr.add"),
                    "struct-arithmetic-needs-numbers",
                ),
                (
                    "a Boolean",
                    beside_a_null("f", reshaped(), "Expr.add"),
                    "struct-arithmetic-needs-numbers",
                ),
                (
                    "a Null",
                    beside_a_null("n", reshaped(), "Expr.sub"),
                    "struct-arithmetic-needs-numbers",
                ),
                ("a joined list", joined(), "nested-structs-share-fields"),
            ] {
                assert_eq!(
                    refused_where_they_run(vec![after(columns, entry, item)]).as_deref(),
                    Some(rule),
                    "{label} in {entry} after {columns:?}"
                );
            }
            let item = beside_a_null(WIDE_DECIMAL, sorted(), "Expr.add");
            assert_eq!(
                refused_where_they_run(vec![after(columns, entry, item)]),
                None,
                "a wide Decimal in {entry} after {columns:?}"
            );
        }
    }
}

/// The walk does not say the dtype of a condition of a list of lists and a list of arrays, so the
/// run asks the rule of a cast by the dtype that Polars resolves: of the value that `cast` follows,
/// and of the value that `repeat` casts.
#[test]
fn a_cast_that_the_walk_cannot_tell_is_refused_where_it_runs() {
    let cast = |dtype: &str| call("Expr.cast", json!({ "dtype": { "dtype": dtype } }));
    let either = |methods: Vec<Value>| {
        let mut calls = vec![
            call(
                "When.then",
                json!({ "statement": column_argument("deep_list") }),
            ),
            call(
                "Then.otherwise",
                json!({ "statement": column_argument("deep_array") }),
            ),
        ];
        calls.extend(methods);
        expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![column_argument("f")]) }),
            ),
            calls,
        )
    };
    let repeated = expression_from(
        call(
            "polars.repeat",
            json!({
                "value": either(vec![call("Expr.first", json!({}))]),
                "n": integer_literal(2),
                "dtype": { "dtype": "List(Null)" },
            }),
        ),
        Vec::new(),
    );
    for held in [
        either(vec![cast("List(Null)")]),
        either(vec![cast("List(List(Null))")]),
        repeated,
    ] {
        let steps = vec![selected(held)];
        assert_eq!(
            ran(steps.clone())
                .steps()
                .last()
                .expect("a step")
                .walk()
                .refusal(),
            None,
            "the run refuses it, not the walk"
        );
        assert_eq!(
            refused_where_they_run(steps).as_deref(),
            Some("cast-gives-the-named-dtype")
        );
    }
}

/// A cast of a `Struct` to a dtype other than `String` gives `Struct` rows. The walk does not say
/// what arithmetic on a `Struct` gives, so the run refuses the cast by the dtype that Polars
/// resolves, and before a call that follows it is executed.
#[test]
fn a_cast_of_a_struct_to_another_dtype_than_string_is_refused_where_it_runs() {
    let cast = |dtype: &str| call("Expr.cast", json!({ "dtype": { "dtype": dtype } }));
    let first = || call("Expr.first", json!({}));
    let one = || call("Expr.add", json!({ "other": integer_literal(1) }));
    let made = |methods: Vec<Value>| {
        expression_from(
            call(
                "polars.struct",
                json!({ "exprs": many(vec![column_argument("a")]) }),
            ),
            methods,
        )
    };
    let repeated = expression_from(
        call(
            "polars.repeat",
            json!({
                "value": made(vec![one(), first()]),
                "n": integer_literal(2),
                "dtype": { "dtype": "Int64" },
            }),
        ),
        Vec::new(),
    );
    let summed = made(vec![one(), cast("Int64"), call("Expr.sum", json!({}))]);
    // `new` is arithmetic on a `Struct`, whose dtype the walk does not say, and `default` an
    // integer.
    let replaced = expression_from(
        col_call("a"),
        vec![call(
            "Expr.replace_strict",
            json!({
                "old": integer_literal(1),
                "new": made(vec![one(), first()]),
                "default": column_argument("a"),
                "return_dtype": { "dtype": "Int64" },
            }),
        )],
    );
    for held in [summed, repeated, replaced] {
        let steps = vec![selected(held)];
        assert_eq!(
            ran(steps.clone())
                .steps()
                .last()
                .expect("a step")
                .walk()
                .refusal(),
            None,
            "the run refuses it, not the walk"
        );
        assert_eq!(
            refused_where_they_run(steps).as_deref(),
            Some("cast-gives-the-named-dtype")
        );
    }
    assert_eq!(
        refused_where_they_run(vec![selected(made(vec![one(), cast("String")]))]),
        None
    );
}

/// A run asks the rules of a cast by the dtype that Polars has where the part stands: of an
/// aggregate, over the columns that a wildcard takes there, which are not the keys, of two columns
/// of one name, which a later call names again or takes as its arguments, and of the element of a
/// pivot, which takes the name of the values.
#[test]
fn a_cast_is_judged_by_the_dtype_of_the_value_where_it_stands() {
    let cast = |dtype: &str| call("Expr.cast", json!({ "dtype": { "dtype": dtype } }));
    let one = || call("Expr.add", json!({ "other": integer_literal(1) }));
    let named = |name: &str| call("Expr.alias", json!({ "name": { "string": name } }));
    let made = |name: &str| {
        expression_from(
            call(
                "polars.struct",
                json!({ "exprs": many(vec![column_argument("a")]) }),
            ),
            vec![named(name)],
        )
    };
    let first_step =
        |items: Vec<Value>| step("t", "LazyFrame.select", json!({ "exprs": many(items) }));
    let grouped = |key: &str, methods: Vec<Value>| {
        grouping(
            "u",
            json!({ "by": many(vec![column_argument(key)]) }),
            vec![call(
                "LazyGroupBy.agg",
                json!({ "aggs": many(vec![expression_from(call("polars.all", json!({})), methods)]) }),
            )],
        )
    };
    // The key `g` holds strings, which `all()` does not take in the group, and the other column a
    // `Struct`.
    let beside_a_string_key = vec![
        first_step(vec![column_argument("g"), made("s")]),
        grouped("g", vec![one(), cast("Int64")]),
    ];
    let two_of_one_name = vec![
        first_step(vec![made("p"), made("q")]),
        step(
            "u",
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression_from(
                call("polars.col", json!({ "name": { "columns": ["p", "q"] } })),
                vec![named("x"), one(), cast("Int64"), call("Expr.name.keep", json!({}))],
            )]) }),
        ),
    ];
    let in_a_pivot = vec![
        first_step(vec![column_argument("g"), column_argument("k"), made("s")]),
        step(
            "u",
            "LazyFrame.pivot",
            json!({
                "on": { "columns": ["g"] },
                "on_columns": { "table": "on_g" },
                "index": { "columns": ["k"] },
                "values": { "columns": ["s"] },
                "aggregate_function": expression_from(
                    call("polars.element", json!({})),
                    vec![
                        call("Expr.name.keep", json!({})),
                        one(),
                        cast("Int64"),
                        call("Expr.first", json!({})),
                    ],
                ),
            }),
        ),
    ];
    // `struct` names its field as the values of a pivot are named, which `field` reads.
    let element = expression_from(call("polars.element", json!({})), Vec::new());
    let by_the_name_of_the_values = vec![
        first_step(vec![column_argument("g"), column_argument("k"), made("s")]),
        step(
            "u",
            "LazyFrame.pivot",
            json!({
                "on": { "columns": ["g"] },
                "on_columns": { "table": "on_g" },
                "index": { "columns": ["k"] },
                "values": { "columns": ["s"] },
                "aggregate_function": expression_from(
                    call("polars.struct", json!({ "exprs": many(vec![element]) })),
                    vec![
                        call("Expr.struct.field", json!({ "name": { "field": "s" } })),
                        one(),
                        cast("Int64"),
                        call("Expr.first", json!({})),
                    ],
                ),
            }),
        ),
    ];
    for steps in [
        beside_a_string_key,
        two_of_one_name,
        in_a_pivot,
        by_the_name_of_the_values,
    ] {
        assert_eq!(
            ran(steps.clone())
                .steps()
                .last()
                .expect("a step")
                .walk()
                .refusal(),
            None,
            "the run refuses it, not the walk"
        );
        assert_eq!(
            refused_where_they_run(steps).as_deref(),
            Some("cast-gives-the-named-dtype")
        );
    }
    // A `Struct` that is the key is not taken, so the cast is of the integers alone.
    let beside_a_struct_key = vec![
        first_step(vec![made("s"), column_argument("a")]),
        grouped("s", vec![cast("Float64")]),
    ];
    assert_eq!(refused_where_they_run(beside_a_struct_key), None);
}

/// The walk does not say what arithmetic on a `Struct` gives, and the step reads a column that the
/// table lacks, which Polars refuses: its error is the answer, not the rule of a value whose dtype
/// the run did not read.
#[test]
fn polars_error_is_the_answer_of_a_step_that_it_refuses() {
    let made = expression_from(
        call(
            "polars.struct",
            json!({ "exprs": many(vec![column_argument("a")]) }),
        ),
        vec![call("Expr.add", json!({ "other": integer_literal(1) }))],
    );
    let missing = col_then(
        "missing",
        vec![call("Expr.add", json!({ "other": integer_literal(1) }))],
    );
    let steps = vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![made, missing]) }),
    )];
    let said = refused_where_they_run(steps).expect("Polars refuses the step");
    assert!(said.contains("missing"), "{said}");
}

/// Polars panics on a `Struct` bound of `clip` where a row holds one. The walk does not say the
/// dtype of arithmetic on a `Struct`, so the run refuses such a bound by the dtype that Polars
/// resolves.
#[test]
fn a_struct_bound_that_the_walk_cannot_tell_is_refused_where_it_runs() {
    let made = expression_from(
        call(
            "polars.struct",
            json!({ "exprs": many(vec![column_argument("a")]) }),
        ),
        vec![
            call("Expr.add", json!({ "other": integer_literal(1) })),
            call("Expr.first", json!({})),
        ],
    );
    for parameter in ["lower_bound", "upper_bound"] {
        let mut bounds = json!({});
        bounds[parameter] = made.clone();
        for root in [
            col_call("a"),
            call("polars.lit", json!({ "value": { "integer": 1 } })),
        ] {
            let clipped = expression_from(root, vec![call("Expr.clip", bounds.clone())]);
            let steps = vec![selected(clipped)];
            assert_eq!(
                ran(steps.clone())
                    .steps()
                    .last()
                    .expect("a step")
                    .walk()
                    .refusal(),
                None,
                "the run refuses it, not the walk"
            );
            assert_eq!(
                refused_where_they_run(steps).as_deref(),
                Some("struct-arithmetic-needs-numbers")
            );
        }
    }
    // In the aggregate of a `pivot`, `struct` names its field as the values are named, which
    // `field` reads.
    let element = || expression_from(call("polars.element", json!({})), Vec::new());
    let bound = expression_from(
        call("polars.struct", json!({ "exprs": many(vec![element()]) })),
        vec![
            call("Expr.struct.field", json!({ "name": { "field": "s" } })),
            call("Expr.add", json!({ "other": integer_literal(1) })),
            call("Expr.first", json!({})),
        ],
    );
    let clipped = expression_from(
        call("polars.element", json!({})),
        vec![
            call("Expr.struct.field", json!({ "name": { "field": "a" } })),
            call("Expr.clip", json!({ "lower_bound": bound })),
            call("Expr.first", json!({})),
        ],
    );
    let held = expression_from(
        call(
            "polars.struct",
            json!({ "exprs": many(vec![column_argument("a")]) }),
        ),
        vec![call("Expr.alias", json!({ "name": { "string": "s" } }))],
    );
    let steps = vec![
        step(
            "t",
            "LazyFrame.select",
            json!({ "exprs": many(vec![column_argument("g"), column_argument("k"), held]) }),
        ),
        step(
            "u",
            "LazyFrame.pivot",
            json!({
                "on": { "columns": ["g"] },
                "on_columns": { "table": "on_g" },
                "index": { "columns": ["k"] },
                "values": { "columns": ["s"] },
                "aggregate_function": clipped,
            }),
        ),
    ];
    assert_eq!(
        refused_where_they_run(steps).as_deref(),
        Some("struct-arithmetic-needs-numbers")
    );
}

/// The run reads a null literal as the rule of a cast reads it in the walk: the rule leaves a cast
/// of one to the tables, which refuse this one as they measured it on values, but for a `List`,
/// whose inner dtype a cast to a `List` of `Null` keeps.
#[test]
fn a_cast_of_a_null_literal_is_judged_as_the_walk_judges_it_where_it_runs() {
    let cast_of_a_null = |dtype: &str, to: &str| {
        selected(expression_from(
            call(
                "polars.lit",
                json!({ "value": { "boolean": null }, "dtype": { "dtype": dtype } }),
            ),
            vec![call("Expr.cast", json!({ "dtype": { "dtype": to } }))],
        ))
    };
    let enumeration = "List(Enum(categories=['a', 'b']))";
    assert_eq!(
        refused_where_they_run(vec![cast_of_a_null("Binary", enumeration)]).as_deref(),
        Some("Polars(Execution)")
    );
    // The value that `repeat` casts is read so too.
    let repeated = selected(expression_from(
        call(
            "polars.repeat",
            json!({
                "value": expression_from(
                    call(
                        "polars.lit",
                        json!({ "value": { "boolean": null }, "dtype": { "dtype": "Binary" } }),
                    ),
                    Vec::new(),
                ),
                "n": integer_literal(2),
                "dtype": { "dtype": enumeration },
            }),
        ),
        Vec::new(),
    ));
    assert_ne!(
        refused_where_they_run(vec![repeated]).as_deref(),
        Some("cast-gives-the-named-dtype")
    );
    assert_eq!(
        refused_where_they_run(vec![cast_of_a_null("List(String)", "List(Null)")]).as_deref(),
        Some("cast-gives-the-named-dtype")
    );
}
