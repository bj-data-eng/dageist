//! What the walk says of nulls, replacements, comparisons and casts.

use crate::support::{
    RequestContext, call, col_call, col_then, column_argument, document, engine_context,
    expression_from, fixture_engine, integer_literal, many, schema, step,
};
use dageist_catalog::allowed::{Context, Outer, Representative, ResultLength};
use dageist_editor::allowed::{After, InsertionPoint};
use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::{
    Dtype, Inputs, RefusalSource, Rule, Schema, Segment, TimeZonePolicy,
};
use serde_json::{Value, json};

fn source() -> Schema {
    schema([
        ("a", Dtype::Int64),
        ("b", Dtype::String),
        ("f", Dtype::Boolean),
        ("k", Dtype::Int64),
    ])
}

fn walk_of(entry: &str, arguments: Value) -> Walk {
    walk_on(entry, arguments, &source())
}

fn walk_on(entry: &str, arguments: Value, source: &Schema) -> Walk {
    let mut inputs = Inputs::new();
    inputs
        .add_frame(
            "other",
            "Other",
            &fixture_engine().frame(schema([("ra", Dtype::Int64), ("rk", Dtype::Int64)])),
        )
        .expect("a first input");
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    let document = Document::read(
        &document(vec![step("s", entry, arguments)]),
        TimeZonePolicy::Validate,
    )
    .expect("a document");
    document.steps()[0]
        .walk(
            0,
            source,
            &inputs.facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the fixture supplies schema and questions")
}

fn select(items: Vec<Value>) -> Value {
    json!({ "exprs": many(items) })
}

fn item(at: usize) -> Vec<Segment> {
    vec![Segment::Parameter("exprs".to_owned()), Segment::Item(at)]
}

fn dtype(word: &str) -> Value {
    json!({ "dtype": word })
}

fn join_on_a_column_of(dtype: Dtype, key: Value) -> Walk {
    let given = json!({
        "left_on": many(vec![key]),
        "right_on": many(vec![column_argument("rk")]),
        "other": { "table": "other" },
    });
    walk_on("LazyFrame.join", given, &schema([("x", dtype)]))
}

#[test]
fn a_replacement_given_many_new_values_beside_one_old_value_is_reported_at_the_replacement() {
    // The sum of a column is one value, and the column `a` is three.
    let one_old = call(
        "Expr.replace",
        json!({ "old": col_then("k", vec![call("Expr.sum", json!({}))]), "new": column_argument("a") }),
    );
    let walked = walk_of(
        "LazyFrame.select",
        select(vec![expression_from(
            json!({ "entry": "polars.col", "arguments": { "name": { "columns": ["b"] } } }),
            vec![one_old],
        )]),
    );
    let refusal = walked.refusal().expect("the walk refuses it");
    assert_eq!(
        refusal.refusal().source(),
        RefusalSource::Rule(Rule::ReplacementValuesMatchInNumber)
    );
    assert_eq!(
        refusal.location().path(),
        [item(0), vec![Segment::Method(0)]].concat()
    );
}

#[test]
fn a_method_that_follows_a_condition_of_identical_values_beside_many_predicates_is_not_a_scalar() {
    // `when(f).then(1).otherwise(1).mod(1)`: the values are one expression, so Polars may drop
    // the predicate and the condition is one value or three, and a method that gives a value for
    // each of what it follows, as the remainder does, gives the same number. It is no aggregate
    // that gives a scalar of any number of values, so what is not counted is still not counted
    // after it: Polars allows the strict replacement with a default of three that it would refuse
    // beside one value.
    let one = || {
        json!({ "expression": { "root": call("polars.lit", json!({
            "value": { "integer": 1 }, "dtype": dtype("Int32") })), "methods": [] } })
    };
    let condition = json!({ "expression": {
        "root": call("polars.when", json!({ "predicates": many(vec![column_argument("f")]) })),
        "methods": [
            call("When.then", json!({ "statement": one() })),
            call("Then.otherwise", json!({ "statement": one() })),
            call("Expr.mod", json!({ "other": integer_literal(1) })),
            call("Expr.replace_strict", json!({
                "old": column_argument("a"), "new": column_argument("f"), "default": column_argument("f") })),
        ],
    } });
    let walked = walk_of("LazyFrame.select", select(vec![condition]));
    assert_eq!(walked.refusal(), None);
}

#[test]
fn a_new_value_and_a_default_of_other_dtypes_are_not_known_to_have_a_supertype() {
    // `new` is integers and the default is a string; each is judged apart, so whether Polars
    // finds a dtype for both is not said, and no call is refused.
    let replace = call(
        "Expr.replace_strict",
        json!({ "old": column_argument("a"), "new": column_argument("a"), "default": column_argument("b") }),
    );
    let walked = walk_of(
        "LazyFrame.select",
        select(vec![col_then("a", vec![replace])]),
    );
    assert_eq!(walked.refusal(), None);
    assert!(walked.not_known().is_some());
}

#[test]
fn the_bounds_of_an_interval_of_other_dtypes_are_not_known_to_have_a_supertype() {
    // The receiver and both bounds have one supertype, so a bound of another dtype than the other
    // is not judged beside the receiver alone: an integer and a truth value find none beside a
    // decimal, where each finds one beside it apart. No call is refused, and what follows is not
    // known.
    let interval = call(
        "Expr.is_between",
        json!({ "lower_bound": column_argument("a"), "upper_bound": column_argument("f") }),
    );
    let walked = walk_of(
        "LazyFrame.select",
        select(vec![col_then("f", vec![interval])]),
    );
    assert_eq!(walked.refusal(), None);
    assert!(walked.not_known().is_some());
    // Bounds of one dtype are judged as they are.
    let same = call(
        "Expr.is_between",
        json!({ "lower_bound": column_argument("a"), "upper_bound": column_argument("k") }),
    );
    let known = walk_of("LazyFrame.select", select(vec![col_then("a", vec![same])]));
    assert_eq!(known.refusal(), None);
    assert!(known.not_known().is_none());
}

#[test]
fn is_close_of_a_date_and_a_numeric_literal_without_an_explicit_dtype_gives_an_unsaid_dtype() {
    // Polars refuses a date and a numeric literal without an explicit dtype as ambiguous for this
    // test, where it takes a numeric value with a dtype, so what the test gives of them is not
    // said, as it is beside a numeric column, whose dtype the literal adapts to.
    let close = call("Expr.is_close", json!({ "other": integer_literal(1) }));
    let as_a_date = call("Expr.cast", json!({ "dtype": dtype("Date") }));
    let after_a_date = walk_of(
        "LazyFrame.select",
        select(vec![col_then(
            "a",
            vec![as_a_date, close.clone(), call("Expr.is_null", json!({}))],
        )]),
    );
    let outer = after_a_date.expressions().last().expect("the expression");
    assert_eq!(outer.insertion_points()[2], None);
    let after_an_integer = walk_of(
        "LazyFrame.select",
        select(vec![col_then(
            "a",
            vec![close, call("Expr.is_null", json!({}))],
        )]),
    );
    assert_eq!(
        after_an_integer
            .expressions()
            .last()
            .expect("the expression")
            .insertion_points()[1],
        Some(InsertionPoint::new(
            Context::step(Outer::Select),
            After::Value {
                dtype: Representative::Boolean,
                result_length: ResultLength::FrameLength
            }
        ))
    );
}

#[test]
fn a_cast_gives_the_dtype_it_is_told_and_the_walk_follows_it() {
    let cast = call(
        "Expr.cast",
        json!({ "dtype": dtype("Int32"), "strict": { "boolean": true } }),
    );
    let walked = walk_of(
        "LazyFrame.select",
        select(vec![col_then(
            "a",
            vec![cast, call("Expr.is_null", json!({}))],
        )]),
    );
    let insertion_points = walked.expressions()[0].insertion_points();
    // After the cast the expression has the dtype it was told, and a test for a null follows it.
    assert_eq!(
        insertion_points[1],
        Some(InsertionPoint::new(
            Context::step(Outer::Select),
            After::Value {
                dtype: Representative::Int32,
                result_length: ResultLength::FrameLength
            }
        ))
    );
    assert_eq!(walked.refusal(), None);
}

#[test]
fn a_cast_to_a_dtype_the_tables_do_not_cover_leaves_what_follows_not_known() {
    // A list of lists is no representative dtype, so no dtype is said of what a cast to it gives.
    let cast = call(
        "Expr.cast",
        json!({ "dtype": dtype("List(List(Float64))") }),
    );
    let walked = walk_of(
        "LazyFrame.select",
        select(vec![col_then(
            "a",
            vec![cast, call("Expr.is_null", json!({}))],
        )]),
    );
    assert_eq!(walked.refusal(), None);
    assert!(walked.not_known().is_some());
}

/// A column of arrays of three given `call` with an argument that is a numeric literal without a
/// dtype and cast to `target`.
fn arrays_given_a_cast_integer(entry: &str, name: &str, target: &str, options: Value) -> Walk {
    let integer = expression_from(
        call("polars.lit", json!({ "value": { "integer": 2 } })),
        vec![call("Expr.cast", json!({ "dtype": dtype(target) }))],
    );
    let mut arguments = options;
    arguments[name] = integer;
    walk_on(
        "LazyFrame.select",
        select(vec![col_then("x", vec![call(entry, arguments)])]),
        &schema([("x", Dtype::Array(Box::new(Dtype::Int64), 3))]),
    )
}

#[test]
fn a_numeric_literal_without_an_explicit_dtype_that_is_cast_has_the_dtype_it_is_cast_to() {
    // Python Polars 2.2.0: `pl.lit(2).cast(pl.Int8)` is an Int8, so the slice it gives is judged
    // where the numeric literal alone has no dtype the walk tells.
    let walked = arrays_given_a_cast_integer(
        "Expr.arr.head",
        "n",
        "Int8",
        json!({ "as_array": { "boolean": true } }),
    );
    assert_eq!(walked.refusal(), None);
    assert_eq!(walked.not_known(), None);
}

#[test]
fn a_numeric_literal_without_an_explicit_dtype_cast_to_a_dtype_the_tables_lack_is_not_known() {
    // A list of lists is no representative dtype, so the dtype of the literal that is cast is not
    // told, and the walk does not say what an array holding it gives.
    let walked = arrays_given_a_cast_integer(
        "Expr.arr.contains",
        "item",
        "List(List(Float64))",
        json!({}),
    );
    assert_eq!(walked.refusal(), None);
    assert!(walked.not_known().is_some());
}

#[test]
fn a_missing_comparison_of_a_column_whose_dtype_is_not_known_is_not_judged_in_a_joins_key() {
    // A list of lists is no representative dtype, so the dtype of what a cast to it gives is not
    // known and whether it holds the numeric literal cannot be said: the walk neither refuses the
    // key nor takes it, but says that it cannot tell.
    let cast = || {
        call(
            "Expr.cast",
            json!({ "dtype": dtype("List(List(Float64))") }),
        )
    };
    for method in ["Expr.eq_missing", "Expr.ne_missing"] {
        let beside = expression_from(
            col_call("x"),
            vec![
                cast(),
                call(method, json!({ "other": integer_literal(300) })),
            ],
        );
        let swapped = expression_from(
            call("polars.lit", json!({ "value": { "integer": 300 } })),
            vec![call(
                method,
                json!({ "other": col_then("x", vec![cast()]) }),
            )],
        );
        for (form, key) in [("beside", beside), ("swapped", swapped)] {
            let walked = join_on_a_column_of(Dtype::Int64, key);
            assert_eq!(walked.refusal(), None, "{method} {form}");
            assert!(walked.not_known().is_some(), "{method} {form}");
        }
    }
}

#[test]
fn a_null_literal_of_another_dtype_given_to_a_fill_leaves_what_it_gives_not_known() {
    // Polars gives the supertype of the two at schema resolution, and the dtype of what it fills
    // at execution, where the null is folded away, for a list, so the walk does not say which.
    let filler = expression_from(
        json!({
            "entry": "polars.lit",
            "arguments": { "value": { "boolean": null }, "dtype": dtype("Float64") },
        }),
        Vec::new(),
    );
    let fill = call("Expr.fill_null", json!({ "value": filler }));
    let walked = walk_of(
        "LazyFrame.select",
        select(vec![col_then(
            "a",
            vec![fill, call("Expr.is_null", json!({}))],
        )]),
    );
    let outer = walked.expressions().last().expect("the expression");
    assert_eq!(outer.insertion_points()[1], None);
    assert_eq!(walked.refusal(), None);
}
