//! What the walk says of the functions that cast the expressions they are given to their supertype:
//! the dtype they give, where they may end a predicate, the `Datetime` values in two time zones
//! they refuse, and what it cannot tell. The expected dtypes are what Python Polars 2.2.0 gives;
//! the engine-fuzz grids hold the same calls to Polars cell by cell.

use crate::support::{
    FixtureEngine, RequestContext, call, column_argument, document, expression_from,
    integer_literal, many, schema, step,
};
use dageist_catalog::allowed::{Context, Outer, Representative, ResultLength};
use dageist_editor::allowed::{After, Ending, InsertionPoint};
use dageist_editor::document::{Document, Walk, WalkedExpression};
use dageist_engine_contract::polars::{DurationError, DurationUse, RangeCount, TemporalDtype};
use dageist_engine_contract::{
    Dtype, Field, Inputs, RefusalSource, Rule, Schema, Segment, TimeUnit, TimeZonePolicy,
};
use serde_json::{Value, json};

fn source() -> Schema {
    schema([
        ("a", Dtype::Int64),
        ("x", Dtype::Float64),
        ("f", Dtype::Boolean),
        ("b", Dtype::String),
        ("t_ms", Dtype::Datetime(TimeUnit::Milliseconds, None)),
        ("t_us", Dtype::Datetime(TimeUnit::Microseconds, None)),
        ("t_ns", Dtype::Datetime(TimeUnit::Nanoseconds, None)),
        (
            "z_ms",
            Dtype::Datetime(TimeUnit::Milliseconds, Some("UTC".to_owned())),
        ),
        (
            "z_us",
            Dtype::Datetime(TimeUnit::Microseconds, Some("UTC".to_owned())),
        ),
        (
            "zb_ms",
            Dtype::Datetime(TimeUnit::Milliseconds, Some("Europe/Berlin".to_owned())),
        ),
        (
            "zb_us",
            Dtype::Datetime(TimeUnit::Microseconds, Some("Europe/Berlin".to_owned())),
        ),
        ("d", Dtype::Date),
        ("n", Dtype::Null),
        ("ls", Dtype::List(Box::new(Dtype::String))),
        ("u_ms", Dtype::Duration(TimeUnit::Milliseconds)),
        ("u_us", Dtype::Duration(TimeUnit::Microseconds)),
        ("u_ns", Dtype::Duration(TimeUnit::Nanoseconds)),
        ("m1", Dtype::Decimal(10, 2)),
        ("m2", Dtype::Decimal(12, 4)),
        ("m3", Dtype::Decimal(38, 10)),
        ("l", Dtype::List(Box::new(Dtype::Int64))),
        ("r3", Dtype::Array(Box::new(Dtype::Int64), 3)),
        ("r4", Dtype::Array(Box::new(Dtype::Int64), 4)),
        ("s1", Dtype::Struct(vec![Field::new("x", Dtype::Int64)])),
        ("s2", Dtype::Struct(vec![Field::new("y", Dtype::Int64)])),
    ])
}

/// The arguments of `function` given `expressions`: all of them as the starred `exprs`, or the
/// first by itself and the others after it, as `coalesce` and `concat_str` take them.
fn arguments(function: &str, expressions: Vec<Value>) -> Value {
    if matches!(function, "polars.coalesce" | "polars.concat_str") {
        let mut expressions = expressions.into_iter();
        let first = expressions.next().expect("a first expression");
        json!({ "exprs": first, "more_exprs": many(expressions.collect()) })
    } else {
        json!({ "exprs": many(expressions) })
    }
}

/// The walk of `step` over the table `source`, asked of the engine `engine`.
fn walked_by(engine: &FixtureEngine, step: Value) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine.context(&request);
    Document::read(&document(vec![step]), TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .walk(
            0,
            &source(),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the fixture supplies schema and questions")
}

/// The walk of `step` over the table `source`.
fn walked(step: Value) -> Walk {
    walked_by(crate::support::fixture_engine(), step)
}

/// The walk of `LazyFrame.select(function(*expressions))`.
fn selecting(function: &str, expressions: Vec<Value>) -> Walk {
    walked(step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression_from(call(function, arguments(function, expressions)), vec![])]) }),
    ))
}

/// The walk of `LazyFrame.select(function(*expressions).method)`, asked of `engine`.
fn selecting_then(
    engine: &FixtureEngine,
    function: &str,
    expressions: Vec<Value>,
    method: Value,
) -> Walk {
    walked_by(
        engine,
        step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression_from(call(function, arguments(function, expressions)), vec![method])]) }),
        ),
    )
}

/// The walk of `LazyFrame.filter(function(*expressions))`.
fn filtering(function: &str, expressions: Vec<Value>) -> Walk {
    walked(step(
        "s",
        "LazyFrame.filter",
        json!({ "predicates": many(vec![expression_from(call(function, arguments(function, expressions)), vec![])]) }),
    ))
}

/// The expression the step holds in `parameter`, which the walk reports after the arguments it
/// holds.
fn held<'a>(walk: &'a Walk, parameter: &str) -> &'a WalkedExpression {
    walk.expressions()
        .iter()
        .find(|expression| {
            expression.location().path()
                == [Segment::Parameter(parameter.to_owned()), Segment::Item(0)]
        })
        .expect("the expression of the step")
}

/// Where a method added after the call would stand: what the call gives.
fn gives(walk: &Walk) -> Option<InsertionPoint> {
    held(walk, "exprs")
        .insertion_points()
        .last()
        .copied()
        .flatten()
}

fn select_after(dtype: Representative, result_length: ResultLength) -> Option<InsertionPoint> {
    Some(InsertionPoint::new(
        Context::step(Outer::Select),
        After::Value {
            dtype,
            result_length,
        },
    ))
}

/// A `Datetime` literal, in the zone `zone`.
fn datetime_in(zone: &str) -> Value {
    expression_from(
        call(
            "polars.datetime",
            json!({
                "year": integer_literal(2026),
                "month": integer_literal(3),
                "day": integer_literal(5),
                "time_zone": { "time_zone": zone },
            }),
        ),
        vec![],
    )
}

fn refused_by(walk: &Walk) -> Option<&'static str> {
    walk.refusal()
        .map(|walked| match walked.refusal().source() {
            RefusalSource::Rule(rule) => rule.name(),
            RefusalSource::Polars(_) => "polars",
            _ => "another source",
        })
}

#[test]
fn a_function_gives_its_dtype_from_the_supertype_of_its_expressions() {
    // Python Polars 2.2.0: an integer with a float is a float for the sum, the least, the mean
    // and the first that is not null, a string beside a numeric value is a string, and the others
    // are Booleans.
    for (function, expressions, dtype) in [
        (
            "polars.sum_horizontal",
            vec![column_argument("a"), column_argument("x")],
            Representative::Float64,
        ),
        (
            "polars.min_horizontal",
            vec![column_argument("a"), column_argument("x")],
            Representative::Float64,
        ),
        (
            "polars.max_horizontal",
            vec![column_argument("a"), column_argument("a")],
            Representative::Int64,
        ),
        (
            "polars.mean_horizontal",
            vec![column_argument("a"), column_argument("a")],
            Representative::Float64,
        ),
        (
            "polars.coalesce",
            vec![column_argument("a"), column_argument("x")],
            Representative::Float64,
        ),
        (
            "polars.concat_str",
            vec![column_argument("b"), column_argument("a")],
            Representative::String,
        ),
        (
            "polars.all_horizontal",
            vec![column_argument("f"), column_argument("f")],
            Representative::Boolean,
        ),
        (
            "polars.any_horizontal",
            vec![column_argument("f")],
            Representative::Boolean,
        ),
    ] {
        let walk = selecting(function, expressions);
        assert_eq!(walk.refusal(), None, "{function}");
        assert_eq!(walk.not_known(), None, "{function}");
        assert_eq!(
            gives(&walk),
            select_after(dtype, ResultLength::FrameLength),
            "{function}"
        );
    }
}

#[test]
fn three_expressions_of_one_class_have_it_as_their_supertype_and_of_more_classes_are_not_known() {
    let alike = selecting(
        "polars.sum_horizontal",
        vec![
            column_argument("a"),
            column_argument("a"),
            column_argument("a"),
        ],
    );
    assert_eq!(alike.not_known(), None);
    assert_eq!(
        gives(&alike),
        select_after(Representative::Int64, ResultLength::FrameLength)
    );
    // Polars takes an integer, a float and a Boolean and gives a float, but it finds that by the
    // supertype of one after another, which the pairs do not say.
    let mixed = selecting(
        "polars.sum_horizontal",
        vec![
            column_argument("a"),
            column_argument("x"),
            column_argument("f"),
        ],
    );
    assert_eq!(mixed.refusal(), None);
    assert!(
        mixed
            .not_known()
            .is_some_and(|reason| reason.contains("three or more expressions of different dtypes")),
        "{:?}",
        mixed.not_known()
    );
    assert_eq!(gives(&mixed), None);
}

#[test]
fn a_numeric_literal_without_an_explicit_dtype_leaves_the_supertype_unsaid() {
    // The tables hold no class for it beside another expression, so the walk does not guess.
    let open = selecting(
        "polars.sum_horizontal",
        vec![integer_literal(1), column_argument("a")],
    );
    assert_eq!(open.refusal(), None);
    assert!(open.not_known().is_some());
    assert_eq!(gives(&open), None);
}

#[test]
fn datetimes_in_two_zones_are_refused_where_the_call_needs_a_supertype_not_where_it_writes_them() {
    for function in [
        "polars.coalesce",
        "polars.min_horizontal",
        "polars.max_horizontal",
        "polars.sum_horizontal",
        "polars.mean_horizontal",
    ] {
        let walk = selecting(
            function,
            vec![datetime_in("UTC"), datetime_in("Europe/Berlin")],
        );
        assert_eq!(
            refused_by(&walk),
            Some("moments-share-a-zone"),
            "{function}"
        );
        let alike = selecting(function, vec![datetime_in("UTC"), datetime_in("UTC")]);
        assert_ne!(
            refused_by(&alike),
            Some("moments-share-a-zone"),
            "{function}"
        );
    }
    // A string is what each `Datetime` is cast to, whatever the zone is.
    let text = selecting(
        "polars.concat_str",
        vec![datetime_in("UTC"), datetime_in("Europe/Berlin")],
    );
    assert_eq!(text.refusal(), None);
    // `Datetime` literals are scalars, and so is the string they are made into.
    assert_eq!(
        gives(&text),
        select_after(Representative::String, ResultLength::Scalar)
    );
}

#[test]
fn a_predicate_that_is_the_call_is_a_boolean_where_the_call_gives_one() {
    let boolean = filtering(
        "polars.all_horizontal",
        vec![column_argument("f"), column_argument("f")],
    );
    assert_eq!(boolean.refusal(), None);
    assert_eq!(
        held(&boolean, "predicates").ending(),
        Some(&Ending::Allowed)
    );
    // The sum of integers is no predicate.
    let integers = filtering(
        "polars.sum_horizontal",
        vec![column_argument("a"), column_argument("a")],
    );
    assert_eq!(
        integers.refusal().map(|walked| walked.refusal().source()),
        Some(RefusalSource::Rule(Rule::FilterPredicateIsBoolean))
    );
}

/// A `Datetime` literal with no time zone.
fn naive_datetime() -> Value {
    expression_from(
        call(
            "polars.datetime",
            json!({ "year": integer_literal(2026), "month": integer_literal(3), "day": integer_literal(5) }),
        ),
        vec![],
    )
}

/// What the receiver of a duration is, as the walk tells the engine of it: the refusal says it.
fn receiver_is_told(_: &str, _: DurationUse, on: &TemporalDtype) -> Result<(), DurationError> {
    Err(DurationError::new(format!("{on:?}")))
}

fn truncating() -> Value {
    call(
        "Expr.dt.truncate",
        json!({ "every": crate::support::string_literal("1d") }),
    )
}

#[test]
fn what_a_call_gives_is_the_unit_the_zone_and_the_width_its_expressions_share() {
    let engine = FixtureEngine::with_duration(receiver_is_told);
    // The supertype of `Datetime` values in nanoseconds is in nanoseconds, and of naive ones naive.
    let nanoseconds = selecting_then(
        &engine,
        "polars.min_horizontal",
        vec![column_argument("t_ns"), column_argument("t_ns")],
        truncating(),
    );
    let said = nanoseconds
        .refusal()
        .expect("the engine's reply is the refusal");
    assert!(
        said.refusal()
            .reason()
            .contains("Datetime(Nanoseconds, None)"),
        "{}",
        said.refusal().reason()
    );
    // The supertype of `Datetime` values in the zone Europe/Berlin is in it, and in microseconds as
    // they are typed.
    let berlin = selecting_then(
        &engine,
        "polars.coalesce",
        vec![datetime_in("Europe/Berlin"), datetime_in("Europe/Berlin")],
        truncating(),
    );
    let said = berlin.refusal().expect("the engine's reply is the refusal");
    assert!(
        said.refusal()
            .reason()
            .contains("Datetime(Microseconds, Some(\"Europe/Berlin\"))"),
        "{}",
        said.refusal().reason()
    );
    // Integers are the width of arrays that are as wide as each other, and an index beyond it
    // is refused.
    let get_by_index = call("Expr.arr.get", json!({ "index": integer_literal(3) }));
    let beyond = selecting_then(
        &engine,
        "polars.coalesce",
        vec![column_argument("r3"), column_argument("r3")],
        get_by_index.clone(),
    );
    assert_eq!(
        beyond.refusal().map(|walked| walked.refusal().source()),
        Some(RefusalSource::Rule(Rule::ArrayPlaceIsInTheWidth))
    );
    let within = selecting_then(
        &engine,
        "polars.coalesce",
        vec![column_argument("r4"), column_argument("r4")],
        get_by_index,
    );
    assert_eq!(within.refusal(), None);
}

#[test]
fn arrays_of_two_widths_and_structs_of_other_fields_have_no_known_supertype() {
    let widths = selecting(
        "polars.coalesce",
        vec![column_argument("r3"), column_argument("r4")],
    );
    assert_eq!(widths.refusal(), None);
    assert!(
        widths
            .not_known()
            .is_some_and(|reason| reason.contains("width")),
        "{:?}",
        widths.not_known()
    );
    let fields = selecting(
        "polars.coalesce",
        vec![column_argument("s1"), column_argument("s2")],
    );
    assert_eq!(fields.refusal(), None);
    assert!(
        fields
            .not_known()
            .is_some_and(|reason| reason.contains("fields")),
        "{:?}",
        fields.not_known()
    );
    // The same width and the same fields are their own supertype.
    for same in ["r3", "s1"] {
        let alike = selecting(
            "polars.coalesce",
            vec![column_argument(same), column_argument(same)],
        );
        assert_eq!(alike.refusal(), None, "{same}");
        assert_eq!(alike.not_known(), None, "{same}");
    }
}

#[test]
fn a_naive_supertype_and_a_datetime_in_utc_are_refused_as_the_ends_of_a_range() {
    // The range from a naive `Datetime` to one in UTC is refused, as the ends of a range are in
    // one zone, where `min_horizontal` of naive `Datetime` values gives the start.
    let engine = FixtureEngine::with_range(|_| Ok(RangeCount::Exact(3)));
    let walk = walked_by(
        &engine,
        step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression_from(
                call(
                    "polars.datetime_range",
                    json!({
                        "start": expression_from(
                            call(
                                "polars.min_horizontal",
                                json!({ "exprs": many(vec![naive_datetime(), naive_datetime()]) }),
                            ),
                            vec![],
                        ),
                        "end": datetime_in("UTC"),
                        "interval": { "duration": "1h" },
                    }),
                ),
                vec![],
            )]) }),
        ),
    );
    assert_eq!(refused_by(&walk), Some("moments-share-a-zone"));
}

#[test]
fn the_refusal_of_a_pair_names_the_dtypes_in_the_order_they_are_written() {
    // Polars finds no supertype of an integer and an array, and says them in that order.
    let walk = selecting(
        "polars.sum_horizontal",
        vec![column_argument("a"), column_argument("r3")],
    );
    let said = walk
        .refusal()
        .expect("an integer beside an array is refused");
    assert!(
        said.refusal()
            .reason()
            .contains("supertype of i64 and array["),
        "{}",
        said.refusal().reason()
    );
}

#[test]
fn a_numeric_literal_kept_dynamic_through_its_calls_leaves_the_supertype_unsaid_too() {
    let open = selecting(
        "polars.sum_horizontal",
        vec![
            expression_from(
                call("polars.lit", json!({ "value": { "integer": 1 } })),
                vec![call("Expr.abs", json!({}))],
            ),
            column_argument("a"),
        ],
    );
    assert_eq!(open.refusal(), None);
    assert!(open.not_known().is_some());
    assert_eq!(gives(&open), None);
}

/// The dtype the walk says the call of the select gives, in full: none where it is only a class.
fn dtype_given(walk: &Walk) -> Option<Dtype> {
    held(walk, "exprs")
        .calls()
        .first()?
        .verdict()?
        .allowance()?
        .result()?
        .dtype()
        .cloned()
}

#[test]
fn what_a_call_gives_of_datetimes_and_durations_of_two_units_is_the_coarsest() {
    // Python Polars 2.2.0: the least, the greatest, the first that is not null and a sum give the
    // coarser of two units as the supertype, whichever is written first.
    let datetime = |unit, zone: Option<&str>| Dtype::Datetime(unit, zone.map(str::to_owned));
    for function in [
        "polars.min_horizontal",
        "polars.max_horizontal",
        "polars.coalesce",
    ] {
        for (expressions, said) in [
            (
                vec![column_argument("t_us"), column_argument("t_ms")],
                datetime(TimeUnit::Milliseconds, None),
            ),
            (
                vec![column_argument("t_ms"), column_argument("t_ns")],
                datetime(TimeUnit::Milliseconds, None),
            ),
            (
                vec![column_argument("t_ns"), column_argument("t_us")],
                datetime(TimeUnit::Microseconds, None),
            ),
            (
                vec![column_argument("z_us"), column_argument("z_ms")],
                datetime(TimeUnit::Milliseconds, Some("UTC")),
            ),
            (
                vec![column_argument("z_ms"), column_argument("z_us")],
                datetime(TimeUnit::Milliseconds, Some("UTC")),
            ),
            (
                vec![column_argument("u_ns"), column_argument("u_us")],
                Dtype::Duration(TimeUnit::Microseconds),
            ),
            (
                vec![
                    column_argument("u_us"),
                    column_argument("u_ms"),
                    column_argument("u_ns"),
                ],
                Dtype::Duration(TimeUnit::Milliseconds),
            ),
        ] {
            let walk = selecting(function, expressions);
            assert_eq!(walk.refusal(), None, "{function} {said}");
            assert_eq!(dtype_given(&walk), Some(said.clone()), "{function} {said}");
        }
    }
    let sum = selecting(
        "polars.sum_horizontal",
        vec![column_argument("u_ns"), column_argument("u_ms")],
    );
    assert_eq!(
        dtype_given(&sum),
        Some(Dtype::Duration(TimeUnit::Milliseconds))
    );
    // The supertype of one expression is in its own unit.
    let one = selecting("polars.min_horizontal", vec![column_argument("t_ns")]);
    assert_eq!(
        dtype_given(&one),
        Some(datetime(TimeUnit::Nanoseconds, None))
    );
}

#[test]
fn what_a_call_gives_of_two_units_is_what_a_method_after_it_follows() {
    let engine = FixtureEngine::with_duration(receiver_is_told);
    for (first, second, said) in [
        ("t_us", "t_ms", "Datetime(Milliseconds, None)"),
        ("t_ns", "t_ns", "Datetime(Nanoseconds, None)"),
        ("t_ns", "t_us", "Datetime(Microseconds, None)"),
    ] {
        let walk = selecting_then(
            &engine,
            "polars.min_horizontal",
            vec![column_argument(first), column_argument(second)],
            truncating(),
        );
        let refusal = walk.refusal().expect("the engine's reply is the refusal");
        assert!(
            refusal.refusal().reason().contains(said),
            "{first} {second}: {}",
            refusal.refusal().reason()
        );
    }
}

#[test]
fn what_a_call_gives_of_decimals_is_the_precision_and_the_scale_polars_gives() {
    // Python Polars 2.2.0: the scale is the greatest of them, and the digits before the point the
    // most of them have, to 38; a sum has 38 digits.
    for (function, expressions, said) in [
        (
            "polars.min_horizontal",
            vec![column_argument("m1"), column_argument("m2")],
            Dtype::Decimal(12, 4),
        ),
        (
            "polars.max_horizontal",
            vec![column_argument("m2"), column_argument("m1")],
            Dtype::Decimal(12, 4),
        ),
        (
            "polars.coalesce",
            vec![column_argument("m1"), column_argument("m3")],
            Dtype::Decimal(38, 10),
        ),
        (
            "polars.min_horizontal",
            vec![column_argument("m1")],
            Dtype::Decimal(10, 2),
        ),
        (
            "polars.sum_horizontal",
            vec![column_argument("m1"), column_argument("m2")],
            Dtype::Decimal(38, 4),
        ),
    ] {
        let walk = selecting(function, expressions);
        assert_eq!(walk.refusal(), None, "{function}");
        assert_eq!(dtype_given(&walk), Some(said.clone()), "{function} {said}");
    }
    // A decimal beside an integer is a decimal whose precision the walk does not follow: it
    // says the class of it and no dtype.
    let beside = selecting(
        "polars.min_horizontal",
        vec![column_argument("m1"), column_argument("a")],
    );
    assert_eq!(dtype_given(&beside), None);
    assert_eq!(
        gives(&beside),
        select_after(Representative::Decimal, ResultLength::FrameLength)
    );
}

#[test]
fn what_a_call_gives_of_datetimes_in_a_zone_is_the_datetime_in_that_zone() {
    // Python Polars 2.2.0: the supertype of `Datetime` values of one zone is in it, whichever zone
    // it is, and in the coarser unit.
    let berlin = |unit| Dtype::Datetime(unit, Some("Europe/Berlin".to_owned()));
    for function in [
        "polars.min_horizontal",
        "polars.max_horizontal",
        "polars.coalesce",
    ] {
        for (expressions, said) in [
            (
                vec![column_argument("zb_us"), column_argument("zb_us")],
                berlin(TimeUnit::Microseconds),
            ),
            (
                vec![column_argument("zb_us"), column_argument("zb_ms")],
                berlin(TimeUnit::Milliseconds),
            ),
        ] {
            let walk = selecting(function, expressions);
            assert_eq!(walk.refusal(), None, "{function}");
            assert_eq!(dtype_given(&walk), Some(said.clone()), "{function} {said}");
        }
    }
}

#[test]
fn a_call_gives_no_dtype_in_full_where_the_supertype_is_not_known() {
    // Three expressions of more than one class, and a numeric literal without an explicit dtype,
    // have a supertype the walk does not say, whatever the units of the `Datetime` values among
    // them are.
    let mixed = selecting(
        "polars.min_horizontal",
        vec![
            column_argument("t_us"),
            column_argument("t_ms"),
            column_argument("d"),
        ],
    );
    assert!(mixed.not_known().is_some(), "{:?}", mixed.not_known());
    assert_eq!(dtype_given(&mixed), None);
    // The engine is asked of what follows only where the walk knows the dtype it follows.
    let engine = FixtureEngine::with_duration(receiver_is_told);
    let followed = selecting_then(
        &engine,
        "polars.min_horizontal",
        vec![
            column_argument("t_us"),
            column_argument("t_ms"),
            column_argument("d"),
        ],
        truncating(),
    );
    assert_eq!(followed.refusal(), None);
    for (column, literal) in [
        ("t_us", integer_literal(1)),
        ("m1", integer_literal(1)),
        ("u_us", integer_literal(1)),
    ] {
        let open = selecting(
            "polars.min_horizontal",
            vec![column_argument(column), literal.clone()],
        );
        assert!(open.not_known().is_some(), "{column}");
        assert_eq!(dtype_given(&open), None, "{column}");
        let followed = selecting_then(
            &engine,
            "polars.min_horizontal",
            vec![column_argument(column), literal],
            truncating(),
        );
        assert_eq!(followed.refusal(), None, "{column}");
    }
}

/// The field `name` of the struct column `column`.
fn field_of(column: &str, name: &str) -> Value {
    expression_from(
        call("polars.col", json!({ "name": { "columns": [column] } })),
        vec![call(
            "Expr.struct.field",
            json!({ "name": { "field": name } }),
        )],
    )
}

/// The field of the struct column `column` after it is renamed `name`.
fn renamed_field_of(column: &str, name: &str) -> Value {
    expression_from(
        call("polars.col", json!({ "name": { "columns": [column] } })),
        vec![
            call(
                "Expr.struct.rename_fields",
                json!({ "names": many(vec![json!({ "string": name })]) }),
            ),
            call("Expr.struct.field", json!({ "name": { "field": name } })),
        ],
    )
}

/// The walk of a select of the items.
fn selecting_items(items: Vec<Value>) -> Walk {
    walked(step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(items) }),
    ))
}

const EVERY_FUNCTION: [&str; 9] = [
    "polars.all_horizontal",
    "polars.any_horizontal",
    "polars.min_horizontal",
    "polars.max_horizontal",
    "polars.sum_horizontal",
    "polars.mean_horizontal",
    "polars.coalesce",
    "polars.concat_str",
    "polars.cum_sum_horizontal",
];

#[test]
fn every_call_is_named_after_the_first_of_its_expressions_and_the_running_sum_cum_sum() {
    // Python Polars 2.2.0 names each call after its first expression, which an item that reads a
    // field of that name beside it repeats, and `cum_sum_horizontal` `cum_sum`.
    for function in EVERY_FUNCTION {
        let call =
            |expressions: Vec<Value>| expression_from(call_of(function, expressions), vec![]);
        let named_x = call(vec![field_of("s1", "x"), column_argument("a")]);
        let named_a = call(vec![column_argument("a"), field_of("s1", "x")]);
        let running = function == "polars.cum_sum_horizontal";
        // The name of the first expression, `x`: written twice beside the field `x`.
        let beside_x = selecting_items(vec![named_x.clone(), field_of("s1", "x")]);
        let by_the_first = refused_by(&beside_x);
        assert_eq!(
            by_the_first,
            (!running).then_some("written-names-are-distinct"),
            "{function} named after its first expression"
        );
        // Written second, the field is not what names it.
        let second_beside_x = selecting_items(vec![named_a.clone(), field_of("s1", "x")]);
        assert_eq!(
            refused_by(&second_beside_x),
            None,
            "{function} is not named after its second expression"
        );
        // The name `cum_sum` is the running sum's alone.
        for item in [&named_x, &named_a] {
            let beside = selecting_items(vec![item.clone(), renamed_field_of("s1", "cum_sum")]);
            assert_eq!(
                refused_by(&beside),
                running.then_some("written-names-are-distinct"),
                "{function} beside a field named cum_sum"
            );
        }
        // Nor is any other name the call's own.
        let other = selecting_items(vec![named_x, field_of("s2", "y")]);
        assert_eq!(refused_by(&other), None, "{function} beside the field y");
    }
}

/// The function `function` given `expressions`.
fn call_of(function: &str, expressions: Vec<Value>) -> Value {
    call(function, arguments(function, expressions))
}

#[test]
fn the_running_sum_is_a_struct_with_a_field_named_for_each_expression() {
    // The fields are named as the expressions are, and Polars refuses a name given twice.
    let one = selecting("polars.cum_sum_horizontal", vec![column_argument("a")]);
    assert_eq!(one.refusal(), None);
    assert_eq!(
        gives(&one),
        select_after(Representative::Struct, ResultLength::FrameLength)
    );
    let two = selecting(
        "polars.cum_sum_horizontal",
        vec![column_argument("a"), column_argument("x")],
    );
    assert_eq!(two.refusal(), None);
    for expressions in [
        vec![column_argument("a"), column_argument("a")],
        vec![integer_literal(1), integer_literal(2)],
        vec![field_of("s1", "x"), field_of("s1", "x")],
    ] {
        let walk = selecting("polars.cum_sum_horizontal", expressions);
        assert_eq!(refused_by(&walk), Some("field-names-fit-the-struct"));
    }
    // A name a field reads is the field's: `x` of a struct is not `a`, and a literal is `literal`.
    let by_a_field = selecting(
        "polars.cum_sum_horizontal",
        vec![
            column_argument("a"),
            field_of("s1", "x"),
            integer_literal(1),
        ],
    );
    assert_eq!(by_a_field.refusal(), None);
    // A field of the running sum is read by its name.
    let read = selecting_then(
        crate::support::fixture_engine(),
        "polars.cum_sum_horizontal",
        vec![column_argument("a"), column_argument("x")],
        call("Expr.struct.field", json!({ "name": { "field": "x" } })),
    );
    assert_eq!(read.refusal(), None);
    let missing = selecting_then(
        crate::support::fixture_engine(),
        "polars.cum_sum_horizontal",
        vec![column_argument("a"), column_argument("x")],
        call("Expr.struct.field", json!({ "name": { "field": "z" } })),
    );
    assert_eq!(refused_by(&missing), Some("field-is-of-the-struct"));
}

#[test]
fn a_sum_that_does_not_ignore_nulls_takes_a_list_an_array_and_a_struct() {
    // Python Polars 2.2.0 fills the nulls of what it sums, which it refuses for a list and an
    // array, only where the sum ignores them; a struct is summed either way.
    for (column, ignored_is_refused) in [("l", true), ("r3", true), ("s1", false)] {
        for (ignores, refused) in [(true, ignored_is_refused), (false, false)] {
            let walk = walked(step(
                "s",
                "LazyFrame.select",
                json!({ "exprs": many(vec![expression_from(
                    call(
                        "polars.sum_horizontal",
                        json!({
                            "exprs": many(vec![column_argument(column), column_argument(column)]),
                            "ignore_nulls": { "boolean": ignores },
                        }),
                    ),
                    vec![],
                )]) }),
            ));
            assert_eq!(
                walk.refusal().is_some(),
                refused,
                "{column} with ignore_nulls {ignores}"
            );
        }
    }
}

#[test]
fn a_sum_that_does_not_ignore_nulls_adds_lists_as_they_are_whatever_they_are_beside() {
    let summing = |first: &str, second: &str, ignores: bool| {
        walked(step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression_from(
                call(
                    "polars.sum_horizontal",
                    json!({
                        "exprs": many(vec![column_argument(first), column_argument(second)]),
                        "ignore_nulls": { "boolean": ignores },
                    }),
                ),
                vec![],
            )]) }),
        ))
    };
    // Python Polars 2.2.0 takes a list, an array or a null beside one another of numeric values,
    // and gives a dtype the walk does not say; it refuses a list of strings or of dates
    // whatever the Boolean is.
    for (first, second) in [("n", "l"), ("l", "r3"), ("r3", "l"), ("l", "l")] {
        let walk = summing(first, second, false);
        assert_eq!(walk.refusal(), None, "{first} beside {second}");
        assert!(
            held(&walk, "exprs")
                .calls()
                .first()
                .and_then(|call| call.verdict())
                .and_then(|verdict| verdict.allowance())
                .is_some(),
            "{first} beside {second}"
        );
    }
    for ignores in [true, false] {
        assert!(summing("ls", "ls", ignores).refusal().is_some());
        assert!(summing("ls", "l", ignores).refusal().is_some());
    }
}
