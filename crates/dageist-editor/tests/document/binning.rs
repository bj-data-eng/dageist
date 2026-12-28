//! What the walk says of the binning methods and of the `cat` namespace: what it refuses of their
//! arguments, what Polars takes of breakpoints beside a column, and the dtypes it tells. The grids
//! of the engine-fuzz package hold the same calls to Polars cell by cell.

use dageist_catalog::allowed::unknown_dtype;
use dageist_editor::allowed::{Allowance, Verdict};
use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::polars::LiteralError;
use dageist_engine_contract::{
    CategoricalPhysical, Categories, DocumentDtype, Dtype, EnumCategories, Field, Inputs,
    LiteralValue, RefusalSource, Scalar, ScalarValue, Schema, TimeZonePolicy,
};
use serde_json::{Value, json};

use crate::support::{
    FixtureEngine, RequestContext, call, categorical, col_call, column_argument, document,
    enumeration, expression_from, fixture_engine, grouping, many, schema, step,
};

fn enum_of(categories: &[&str]) -> Dtype {
    Dtype::Enum(EnumCategories::listed_of(
        categories
            .iter()
            .map(|category| (*category).to_owned())
            .collect(),
    ))
}

fn table() -> Schema {
    schema([
        ("i", Dtype::Int64),
        ("i8", Dtype::Int8),
        ("u", Dtype::UInt64),
        ("f", Dtype::Float32),
        ("h", Dtype::Float16),
        ("finest", Dtype::Decimal(38, 38)),
        ("n", Dtype::Decimal(10, 2)),
        ("fine", Dtype::Decimal(38, 37)),
        ("whole18", Dtype::Decimal(18, 0)),
        ("whole20", Dtype::Decimal(20, 0)),
        ("s", Dtype::String),
        ("b", Dtype::Boolean),
        ("d", Dtype::Date),
        ("c", categorical()),
        ("e", enumeration()),
        (
            "wide",
            Dtype::Enum(EnumCategories::listed_of(
                (0..1_001).map(|at| format!("c{at}")).collect(),
            )),
        ),
        (
            "named",
            Dtype::Categorical(Categories::new("n", "", CategoricalPhysical::UInt8)),
        ),
        ("l", Dtype::List(Box::new(Dtype::Int64))),
        ("st", Dtype::Struct(vec![Field::new("x", Dtype::Int64)])),
    ])
}

/// What the engine answers of a cast of a breakpoint: an integer for a string of one and for a
/// number, the string of a value for a `String`, and Polars' refusal of the rest.
fn casting(value: &LiteralValue, dtype: &DocumentDtype) -> Result<Scalar, LiteralError> {
    let refused = || LiteralError::new("casting from string to date is not supported".to_owned());
    let scalar = |value| Scalar::new(dtype.as_dtype().clone(), value).expect("a scalar");
    Ok(match (value, dtype.as_dtype()) {
        (LiteralValue::String(text), Dtype::Int64) => scalar(ScalarValue::Integer(
            text.parse::<i128>().map_err(|_| refused())?,
        )),
        (LiteralValue::Integer(value), Dtype::String) => {
            scalar(ScalarValue::String(value.to_string()))
        }
        // Polars writes a float with its point.
        (LiteralValue::Float(value), Dtype::String) => {
            scalar(ScalarValue::String(format!("{:?}", value.get())))
        }
        (LiteralValue::Integer(value), Dtype::Date) => scalar(ScalarValue::Date(
            i32::try_from(*value).map_err(|_| refused())?,
        )),
        (LiteralValue::Integer(value), Dtype::Boolean) => scalar(ScalarValue::Boolean(*value != 0)),
        (LiteralValue::String(text), Dtype::Float64) => scalar(ScalarValue::Float64(
            text.parse::<f64>().map_err(|_| refused())?.to_bits(),
        )),
        // The bits of 0.5 and 1.5, and of 1 for what a `Float16` rounds to it.
        (LiteralValue::String(text), Dtype::Float16) => {
            scalar(ScalarValue::Float16(match text.as_str() {
                "0.5" => 0x3800,
                "1" | "1.00000001" => 0x3C00,
                "1.5" => 0x3E00,
                _ => return Err(refused()),
            }))
        }
        _ => return Err(refused()),
    })
}

fn walk_with(text: &str, engine: &FixtureEngine) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine.context(&request);
    let document = Document::read(text, TimeZonePolicy::Validate).expect("a document");
    let inputs = Inputs::new();
    document.steps()[0]
        .walk(
            0,
            &table(),
            &inputs.facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the engine answers")
}

fn select_document(column: &str, methods: Vec<Value>) -> String {
    document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression_from(col_call(column), methods)]) }),
    )])
}

/// What the walk says of a select of the column `column` followed by `methods`.
fn selected(column: &str, methods: Vec<Value>) -> Walk {
    walk_with(
        &select_document(column, methods),
        &FixtureEngine::with_cast_literal(casting),
    )
}

/// The name of the rule that refuses the walk, or `None` where nothing does.
fn rule_of(walk: &Walk) -> Option<&'static str> {
    walk.refusal().map(|found| match found.refusal().source() {
        RefusalSource::Rule(rule) => rule.name(),
        _ => "not a rule",
    })
}

/// The dtype the walk tells of the call numbered `at` of the last expression, its root first.
fn told(walk: &Walk, at: usize) -> Option<Dtype> {
    walk.expressions().last()?.calls()[at]
        .verdict()
        .and_then(Verdict::allowance)
        .and_then(Allowance::result)
        .and_then(|result| result.dtype())
        .cloned()
}

fn integers(values: &[i64]) -> Value {
    json!({ "list": values.iter().map(|value| json!({ "integer": value })).collect::<Vec<_>>() })
}

fn floats(values: &[f64]) -> Value {
    json!({ "list": values.iter().map(|value| json!({ "float": value })).collect::<Vec<_>>() })
}

fn strings(values: &[&str]) -> Value {
    json!({ "list": values.iter().map(|value| json!({ "string": value })).collect::<Vec<_>>() })
}

fn no_labels() -> Value {
    json!({ "boolean": false })
}

/// The call of `entry` whose first parameter is `parameter`, given `given`, with no labels.
fn binned(entry: &str, parameter: &str, given: Value) -> Value {
    let mut arguments = json!({ "labels": no_labels() });
    arguments[parameter] = given;
    call(entry, arguments)
}

fn intervals(breaks: Value) -> Value {
    binned("Expr.bin_intervals", "intervals", breaks)
}

fn labelled(breaks: Value, labels: Value) -> Value {
    call(
        "Expr.bin_intervals",
        json!({ "intervals": breaks, "labels": labels }),
    )
}

#[test]
fn a_count_of_bins_is_within_its_bounds() {
    for (entry, parameter) in [
        ("Expr.bin_intervals", "intervals"),
        ("Expr.bin_quantiles", "quantiles"),
        ("Expr.bin_ranks", "ranks"),
    ] {
        for (count, refused) in [(1, false), (100_000, false), (0, true), (100_001, true)] {
            let walk = selected(
                "i",
                vec![binned(entry, parameter, json!({ "integer": count }))],
            );
            assert_eq!(
                rule_of(&walk),
                refused.then_some("bin-count-is-within-bounds"),
                "{entry} of {count}"
            );
        }
    }
}

#[test]
fn the_arguments_of_a_binning_method_are_in_a_form_that_python_takes() {
    let refused = |entry: &str, parameter: &str, given: Value| {
        let walk = selected("i", vec![binned(entry, parameter, given)]);
        rule_of(&walk)
    };
    let form = Some("bin-argument-is-valid");
    assert_eq!(
        refused("Expr.bin_intervals", "intervals", json!({ "float": 2.0 })),
        form
    );
    assert_eq!(
        refused("Expr.bin_ranks", "ranks", json!({ "float": 0.5 })),
        form
    );
    assert_eq!(
        refused("Expr.bin_quantiles", "quantiles", json!({ "float": 0.5 })),
        None
    );
    assert_eq!(
        refused("Expr.bin_quantiles", "quantiles", json!({ "float": 1.5 })),
        form
    );
    assert_eq!(
        refused("Expr.bin_ranks", "ranks", floats(&[0.5, 0.25])),
        form
    );
    assert_eq!(
        refused("Expr.bin_ranks", "ranks", floats(&[0.25, 0.25])),
        None
    );
    assert_eq!(
        refused("Expr.bin_quantiles", "quantiles", strings(&["0.5"])),
        form
    );
    assert_eq!(
        refused(
            "Expr.bin_ranks",
            "ranks",
            json!({ "list": [{ "boolean": true }] })
        ),
        form
    );
    // A Boolean is no fraction, also in a list that holds a number.
    for (entry, parameter) in [
        ("Expr.bin_quantiles", "quantiles"),
        ("Expr.bin_ranks", "ranks"),
    ] {
        for items in [
            [json!({ "integer": 0 }), json!({ "boolean": true })],
            [json!({ "boolean": false }), json!({ "float": 0.5 })],
        ] {
            assert_eq!(
                refused(entry, parameter, json!({ "list": items })),
                form,
                "{entry}"
            );
        }
    }
    // Python makes no `Series` of values of two dtypes.
    assert_eq!(
        refused(
            "Expr.bin_intervals",
            "intervals",
            json!({ "list": [{ "integer": 1 }, { "float": 2.0 }] })
        ),
        Some("bin-breaks-are-valid")
    );
}

#[test]
fn labels_are_one_for_each_bin_and_differ() {
    let walked = |labels: Value| {
        let walk = selected("i", vec![labelled(integers(&[2]), labels)]);
        rule_of(&walk)
    };
    let labels = Some("bin-labels-are-one-for-each-bin");
    assert_eq!(walked(no_labels()), None);
    assert_eq!(walked(strings(&["a", "b"])), None);
    assert_eq!(walked(strings(&["a"])), labels);
    assert_eq!(walked(strings(&["a", "b", "c"])), labels);
    assert_eq!(walked(strings(&["a", "a"])), labels);
    assert_eq!(walked(json!({ "string": "ab" })), labels);
    assert_eq!(walked(json!({ "boolean": true })), labels);
    // Two bins of a count take two labels.
    let counted = |labels: Value| {
        let walk = selected("i", vec![labelled(json!({ "integer": 2 }), labels)]);
        rule_of(&walk)
    };
    assert_eq!(counted(strings(&["a", "b"])), None);
    assert_eq!(counted(strings(&["a"])), labels);
}

#[test]
fn a_count_of_intervals_takes_a_numeric_column_alone() {
    let count = || intervals(json!({ "integer": 2 }));
    for name in ["i", "f", "n", "u"] {
        assert_eq!(rule_of(&selected(name, vec![count()])), None, "{name}");
    }
    for name in ["s", "b", "d", "e"] {
        assert_eq!(
            rule_of(&selected(name, vec![count()])),
            Some("bin-count-takes-numeric"),
            "{name}"
        );
    }
}

#[test]
fn breakpoints_hold_no_null_and_do_not_decrease_once_they_are_cast() {
    let walked = |name: &str, breaks: Value| {
        let walk = selected(name, vec![intervals(breaks)]);
        rule_of(&walk)
    };
    let breaks = Some("bin-breaks-are-valid");
    assert_eq!(walked("i", integers(&[1, 1, 2])), None);
    assert_eq!(walked("i", integers(&[2, 1])), breaks);
    assert_eq!(walked("i", floats(&[1.5, 0.5])), breaks);
    assert_eq!(
        walked("i", json!({ "list": [{ "boolean": null }] })),
        breaks
    );
    assert_eq!(walked("i", integers(&[])), None);
    // The strings of numbers are cast to the dtype of the column, and compared as it orders them.
    assert_eq!(walked("i", strings(&["9", "10"])), None);
    assert_eq!(walked("i", strings(&["10", "9"])), breaks);
    assert_eq!(walked("i", strings(&["x"])), breaks);
    // Numbers beside a `String` column are cast to strings, which order `10` before `9`.
    assert_eq!(walked("s", integers(&[9, 10])), breaks);
    assert_eq!(walked("s", integers(&[10, 9])), None);
    assert_eq!(walked("s", strings(&["a", "b"])), None);
    assert_eq!(walked("s", strings(&["b", "a"])), breaks);
    assert_eq!(walked("c", strings(&["a", "b"])), None);
    assert_eq!(walked("c", integers(&[1])), breaks);
    assert_eq!(walked("b", integers(&[0, 2])), None);
    assert_eq!(walked("b", integers(&[2, 0])), breaks);
    assert_eq!(walked("d", integers(&[1, 2])), None);
    assert_eq!(walked("d", integers(&[2, 1])), breaks);
    // A column that is not orderable is refused by the tables, not for its breakpoints.
    assert_eq!(walked("l", integers(&[2, 1])), Some("not a rule"));
}

/// The engine gives back no scalar of a `Decimal`, so the walk parses a string beside one as
/// Polars does, and refuses a Boolean itself.
#[test]
fn breakpoints_beside_a_decimal_are_numbers() {
    let walked = |breaks: Value| {
        let walk = selected("n", vec![intervals(breaks)]);
        rule_of(&walk)
    };
    let breaks = Some("bin-breaks-are-valid");
    assert_eq!(walked(strings(&["9", "10"])), None);
    assert_eq!(walked(strings(&["10", "9"])), breaks);
    assert_eq!(walked(strings(&["x"])), breaks);
    assert_eq!(
        walked(json!({ "list": [{ "boolean": false }, { "boolean": true }] })),
        breaks
    );
    // The column keeps two places: a string is rounded to them, a half to the even digit.
    assert_eq!(walked(strings(&["1.004", "1.001"])), None);
    assert_eq!(walked(strings(&["1.015", "1.02"])), None);
    assert_eq!(walked(strings(&["1.006", "1.004"])), breaks);
    assert_eq!(walked(strings(&["-1.004", "-1.006"])), breaks);
    assert_eq!(walked(strings(&["999", "1e3"])), None);
    assert_eq!(walked(strings(&["1e3", "999"])), breaks);
    assert_eq!(walked(strings(&["+.5", "5."])), None);
    assert_eq!(walked(strings(&["inf"])), breaks);
    assert_eq!(walked(strings(&[""])), breaks);
    // Ten digits, two of them places.
    assert_eq!(walked(strings(&["99999999.99"])), None);
    assert_eq!(walked(strings(&["100000000"])), breaks);
}

/// Polars casts an integer breakpoint and the column to their supertype, which is
/// `Decimal(38, scale)` for these columns and holds no integer of `10^(38 - scale)` or more.
#[test]
fn an_integer_breakpoint_fits_the_supertype_of_a_decimal() {
    let walked = |name: &str, breaks: Value| {
        let walk = selected(name, vec![intervals(breaks)]);
        rule_of(&walk)
    };
    let breaks = Some("bin-breaks-are-valid");
    assert_eq!(walked("fine", integers(&[-9, 9])), None);
    assert_eq!(walked("fine", integers(&[10])), breaks);
    assert_eq!(walked("fine", integers(&[-10])), breaks);
    assert_eq!(walked("fine", integers(&[1, 10])), breaks);
    // Two places leave 36 digits, which hold every integer of a document.
    assert_eq!(walked("n", integers(&[i64::MIN, i64::MAX])), None);
}

/// Python makes one `Series` of a list, of the dtype of its first item, so a list is judged by
/// the values that the `Series` holds: a float first makes floats of the integers after it, and an
/// integer first makes integers of the Booleans after it.
#[test]
fn a_list_of_two_kinds_is_judged_as_the_series_python_makes_of_it() {
    let walked = |name: &str, breaks: Value| {
        let walk = selected(name, vec![intervals(breaks)]);
        rule_of(&walk)
    };
    let breaks = Some("bin-breaks-are-valid");
    let list = |items: [Value; 2]| json!({ "list": items });
    let float_first =
        |one: f64, two: i64| list([json!({ "float": one }), json!({ "integer": two })]);
    let boolean_after = |one: i64| list([json!({ "integer": one }), json!({ "boolean": true })]);
    assert_eq!(walked("i", float_first(1.5, 1)), breaks);
    assert_eq!(walked("i", float_first(1.5, 2)), None);
    assert_eq!(walked("i", boolean_after(2)), breaks);
    assert_eq!(walked("i", boolean_after(1)), None);
    // A `String` column takes `1.0` and `1.0`, which the two items are.
    assert_eq!(walked("s", float_first(1.0, 1)), None);
    // The supertype of a `Decimal` and a `Float64` is a `Float64`, which holds 10.
    assert_eq!(walked("fine", float_first(0.5, 10)), None);
    // `True` is the integer 1, which no `Decimal(38, 38)` holds.
    assert_eq!(walked("finest", boolean_after(0)), breaks);
    assert_eq!(walked("fine", boolean_after(0)), None);
}

/// Two integers that the supertype holds as one value do not decrease.
#[test]
fn breakpoints_are_ordered_once_the_column_of_floats_holds_them() {
    let walked = |name: &str, breaks: Value| {
        let walk = selected(name, vec![intervals(breaks)]);
        rule_of(&walk)
    };
    let past = 1_i64 << 53;
    assert_eq!(walked("f", integers(&[past + 1, past])), None);
    assert_eq!(
        walked("f", integers(&[past + 2, past + 1])),
        Some("bin-breaks-are-valid")
    );
    assert_eq!(
        walked("i", integers(&[past + 1, past])),
        Some("bin-breaks-are-valid")
    );
}

#[test]
fn strings_beside_a_float16_are_compared_as_the_column_holds_them() {
    let walked = |breaks: Value| {
        let walk = selected("h", vec![intervals(breaks)]);
        rule_of(&walk)
    };
    assert_eq!(walked(strings(&["0.5", "1.5"])), None);
    assert_eq!(
        walked(strings(&["1.5", "0.5"])),
        Some("bin-breaks-are-valid")
    );
    assert_eq!(walked(strings(&["1.00000001", "1"])), None);
}

#[test]
fn breakpoints_beside_an_enum_are_categories_in_their_order() {
    let walked = |name: &str, breaks: Value| {
        let walk = selected(name, vec![intervals(breaks)]);
        rule_of(&walk)
    };
    let breaks = Some("bin-breaks-are-valid");
    assert_eq!(walked("e", strings(&["a", "b"])), None);
    assert_eq!(walked("e", strings(&["b", "a"])), breaks);
    assert_eq!(walked("e", strings(&["z"])), breaks);
    assert_eq!(walked("e", integers(&[1])), breaks);
    // The walk judges no category past its bound.
    assert_eq!(walked("wide", strings(&["z"])), None);
}

#[test]
fn an_engine_failure_on_a_cast_of_a_breakpoint_ends_the_walk() {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let engine = FixtureEngine::with_failing_cast_literal();
    let context = engine.context(&request);
    let document = Document::read(
        &select_document("s", vec![intervals(integers(&[1]))]),
        TimeZonePolicy::Validate,
    )
    .expect("a document");
    let inputs = Inputs::new();
    let walked = document.steps()[0].walk(
        0,
        &table(),
        &inputs.facts(context.engine, context.request),
        context.questions(),
    );
    assert!(walked.expect_err("the engine failed").is_cancelled());
}

#[test]
fn a_bin_is_an_enum_of_the_labels_or_its_index() {
    let walk = selected(
        "i",
        vec![labelled(integers(&[2]), strings(&["low", "high"]))],
    );
    assert_eq!(told(&walk, 1), Some(enum_of(&["low", "high"])));
    // The labels decide the categories, whatever the column is.
    let walk = selected("e", vec![labelled(strings(&["b"]), strings(&["q", "p"]))]);
    assert_eq!(told(&walk, 1), Some(enum_of(&["q", "p"])));
    let walk = selected("i", vec![intervals(integers(&[2]))]);
    assert_eq!(told(&walk, 1), Some(Dtype::UInt32));
}

/// The breakpoints of a `Struct` are of the supertype of the column and the `Series` of the list
/// where both are numeric, and of the column's dtype otherwise.
#[test]
fn include_intervals_gives_the_breakpoints_in_the_dtype_polars_bins_in() {
    let given = |name: &str, spec: Value| {
        let walk = selected(
            name,
            vec![call(
                "Expr.bin_intervals",
                json!({
                    "intervals": spec,
                    "labels": no_labels(),
                    "include_intervals": { "boolean": true },
                }),
            )],
        );
        assert_eq!(rule_of(&walk), None, "{name}");
        told(&walk, 1)
    };
    let of = |breakpoint: Dtype| {
        Some(Dtype::Struct(vec![
            Field::new("bin", Dtype::UInt32),
            Field::new("left", breakpoint.clone()),
            Field::new("right", breakpoint),
        ]))
    };
    assert_eq!(given("i8", integers(&[1])), of(Dtype::Int64));
    assert_eq!(given("u", integers(&[1])), of(Dtype::Int128));
    assert_eq!(given("f", integers(&[1])), of(Dtype::Float64));
    assert_eq!(given("i8", floats(&[1.5])), of(Dtype::Float64));
    assert_eq!(given("n", integers(&[1])), of(Dtype::Decimal(38, 2)));
    // A `Decimal` of 19 digits before its point or more holds every integer, and is kept.
    assert_eq!(given("whole18", integers(&[1])), of(Dtype::Decimal(38, 0)));
    assert_eq!(given("whole20", integers(&[1])), of(Dtype::Decimal(20, 0)));
    assert_eq!(given("n", floats(&[1.5])), of(Dtype::Float64));
    assert_eq!(given("i8", integers(&[])), of(Dtype::Int8));
    assert_eq!(given("i8", json!({ "integer": 2 })), of(Dtype::Int8));
    assert_eq!(given("s", strings(&["a"])), of(Dtype::String));
    assert_eq!(given("e", strings(&["a"])), of(enumeration()));
}

/// With `include_intervals` the call gives a `Struct`, which is no predicate, whether it is one
/// value or a value of each row.
#[test]
fn a_struct_of_bins_and_breakpoints_is_no_predicate() {
    let with_intervals = call(
        "Expr.bin_intervals",
        json!({
            "intervals": { "integer": 2 },
            "labels": no_labels(),
            "include_intervals": { "boolean": true },
        }),
    );
    for methods in [
        vec![with_intervals.clone()],
        vec![call("Expr.first", json!({})), with_intervals],
    ] {
        let walk = walk_with(
            &document(vec![step(
                "s",
                "LazyFrame.filter",
                json!({ "predicates": many(vec![expression_from(col_call("i"), methods)]) }),
            )]),
            fixture_engine(),
        );
        assert_eq!(rule_of(&walk), Some("filter-predicate-is-boolean"));
    }
}

/// The walk does not keep the precision and the scale of a `Decimal` past the first method. It
/// then claims no dtype for the breakpoints that an integer list gives back beside one, and the
/// `Float64` of a float list, which is the supertype whatever they are.
#[test]
fn a_decimal_of_unknown_precision_claims_no_dtype_beside_integers() {
    let given = |breaks: Value| {
        let walk = selected(
            "n",
            vec![
                call("Expr.first", json!({})),
                call(
                    "Expr.bin_intervals",
                    json!({
                        "intervals": breaks,
                        "labels": no_labels(),
                        "include_intervals": { "boolean": true },
                    }),
                ),
            ],
        );
        assert_eq!(rule_of(&walk), None);
        told(&walk, 2)
    };
    let sides = |dtype: Option<Dtype>| match dtype {
        Some(Dtype::Struct(fields)) => fields
            .iter()
            .skip(1)
            .map(|field| field.dtype().clone())
            .collect::<Vec<_>>(),
        other => panic!("{other:?} is no struct"),
    };
    assert_eq!(
        sides(given(integers(&[1]))),
        [unknown_dtype(), unknown_dtype()]
    );
    assert_eq!(
        sides(given(floats(&[1.5]))),
        [Dtype::Float64, Dtype::Float64]
    );
}

#[test]
fn bins_by_the_data_are_no_join_key() {
    let joined = |method: Value| {
        let key = expression_from(col_call("i"), vec![method]);
        let text = document(vec![step(
            "s",
            "LazyFrame.join",
            json!({
                "other": { "table": "other" },
                "left_on": many(vec![key.clone()]),
                "right_on": many(vec![key]),
            }),
        )]);
        let mut inputs = Inputs::new();
        inputs
            .add_frame("other", "Other", &fixture_engine().frame(table()))
            .expect("a first input");
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let engine = fixture_engine();
        let context = engine.context(&request);
        let document = Document::read(&text, TimeZonePolicy::Validate).expect("a document");
        let walk = document.steps()[0]
            .walk(
                0,
                &table(),
                &inputs.facts(context.engine, context.request),
                context.questions(),
            )
            .expect("the engine answers");
        walk.refusal().is_some()
    };
    assert!(!joined(intervals(integers(&[2]))));
    assert!(joined(intervals(json!({ "integer": 2 }))));
    assert!(joined(binned(
        "Expr.bin_quantiles",
        "quantiles",
        floats(&[0.5])
    )));
    assert!(joined(binned("Expr.bin_ranks", "ranks", floats(&[0.5]))));
}

/// Polars reads the `partition_by` of a window in a group by by what it holds, so it refuses one
/// whose bins the data decide, even where the key is a literal.
#[test]
fn bins_by_the_data_are_no_partition_of_a_window_in_a_group_by() {
    let windowed = |bins: Value| {
        let literal = expression_from(
            call("polars.lit", json!({ "value": { "integer": 1 } })),
            vec![bins],
        );
        let aggregate = expression_from(
            col_call("i"),
            vec![
                call("Expr.sum", json!({})),
                call("Expr.over", json!({ "partition_by": many(vec![literal]) })),
            ],
        );
        let walk = walk_with(
            &document(vec![grouping(
                "g",
                json!({ "by": many(vec![column_argument("s")]) }),
                vec![call(
                    "LazyGroupBy.agg",
                    json!({ "aggs": many(vec![aggregate]) }),
                )],
            )]),
            fixture_engine(),
        );
        rule_of(&walk)
    };
    assert_eq!(windowed(intervals(integers(&[2]))), None);
    assert_eq!(
        windowed(intervals(json!({ "integer": 2 }))),
        Some("key-is-elementwise")
    );
}

#[test]
fn a_cat_method_follows_a_categorical_or_an_enum() {
    let methods = [
        call("Expr.cat.len_bytes", json!({})),
        call("Expr.cat.len_chars", json!({})),
        call(
            "Expr.cat.starts_with",
            json!({ "prefix": { "string": "a" } }),
        ),
        call("Expr.cat.ends_with", json!({ "suffix": { "string": "a" } })),
        call("Expr.cat.slice", json!({ "offset": { "integer": 0 } })),
    ];
    for method in &methods {
        for name in ["c", "e", "named", "wide"] {
            assert_eq!(
                rule_of(&selected(name, vec![method.clone()])),
                None,
                "{name}"
            );
        }
        for name in ["s", "i", "l", "st", "b"] {
            assert_eq!(
                rule_of(&selected(name, vec![method.clone()])),
                Some("cat-method-takes-categories"),
                "{name} {method}"
            );
        }
    }
    let sliced = selected(
        "c",
        vec![call(
            "Expr.cat.slice",
            json!({ "offset": { "integer": 0 }, "length": { "integer": -1 } }),
        )],
    );
    assert_eq!(rule_of(&sliced), Some("range-is-valid"));
}

#[test]
fn physical_gives_the_dtype_of_the_codes_of_the_categories() {
    let codes = |name: &str| {
        told(
            &selected(name, vec![call("Expr.cat.physical", json!({}))]),
            1,
        )
    };
    assert_eq!(codes("e"), Some(Dtype::UInt8));
    assert_eq!(codes("wide"), Some(Dtype::UInt16));
    assert_eq!(codes("c"), Some(Dtype::UInt32));
    assert_eq!(codes("named"), Some(Dtype::UInt8));
}

#[test]
fn to_gives_the_dtype_it_names_and_takes_codes_alone() {
    let to = |dtype: &str| call("Expr.cat.to", json!({ "dtype": { "dtype": dtype } }));
    let walk = selected("i", vec![to("Enum(categories=['x', 'y'])")]);
    assert_eq!(told(&walk, 1), Some(enum_of(&["x", "y"])));
    // The categories of what it gives are those that `physical` reads.
    let walk = selected(
        "i",
        vec![
            to("Enum(categories=['x', 'y'])"),
            call("Expr.cat.physical", json!({})),
        ],
    );
    assert_eq!(told(&walk, 2), Some(Dtype::UInt8));
    assert_eq!(rule_of(&selected("i", vec![to("Categorical")])), None);
    assert_eq!(
        rule_of(&selected("i", vec![to("String")])),
        Some("cat-to-takes-categories")
    );
    for name in ["st", "s"] {
        assert_eq!(
            rule_of(&selected(name, vec![to("Categorical")])),
            Some("cat-to-takes-codes"),
            "{name}"
        );
    }
}
