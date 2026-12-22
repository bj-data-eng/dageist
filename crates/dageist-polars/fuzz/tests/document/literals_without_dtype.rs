//! A numeric literal without an explicit dtype is a dyn literal that adapts to the operand it is
//! used with, and the tables are measured with columns of a fixed dtype. What the walk says of an
//! expression that holds one is held to what Polars gives the same expression: it says the dtype
//! Polars gives, or that it does not know, and never another.

use dageist_catalog::allowed::Representative;
use dageist_editor::allowed::{After, Ending, Unknown};
use dageist_editor::document::Document;
use dageist_engine_contract::{Inputs, TimeZonePolicy};
use dageist_polars::polars_types::{from_polars_dtype, from_polars_schema};
use polars::prelude::*;
use serde_json::{Value, json};

use crate::support::{
    RequestContext, call, col_then, column_argument, document, engine_context, expression_from,
    integer_literal, many, step,
};

fn source() -> DataFrame {
    df!(
        "u8" => [1_u8, 2],
        "f32" => [1.0_f32, 2.0],
        "i8" => [1_i8, 2],
        "a" => [1_i64, 2],
        "f" => [true, false],
    )
    .expect("the table")
}

fn float_literal(number: f64) -> Value {
    expression_from(
        call("polars.lit", json!({ "value": { "float": number } })),
        vec![],
    )
}

/// The dtype class the walk gives after the last method of the select item `item`, if it knows.
fn walked(item: Value) -> Option<Representative> {
    let request = RequestContext::within(std::time::Duration::from_secs(3600));
    let context = engine_context(&request);
    let text = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![item]) }),
    )]);
    let document = Document::read(&text, TimeZonePolicy::Validate).expect("a document");
    let walk = document.steps()[0]
        .walk(
            0,
            &from_polars_schema(source().schema()),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the in-process engine answers");
    let expression = walk.expressions().last().expect("the item");
    match expression
        .insertion_points()
        .last()
        .copied()
        .flatten()?
        .after()
    {
        After::Value { dtype, .. } => Some(dtype),
        _ => None,
    }
}

/// What Polars gives `expression` selected from the table.
fn polars(expression: Expr) -> Option<Representative> {
    let schema = source().lazy().select([expression]).collect_schema().ok()?;
    let (_, dtype) = schema.iter().next()?;
    Representative::of(&from_polars_dtype(dtype))
}

/// The walk says what Polars gives, or that it does not know.
#[track_caller]
fn agrees(walk: Option<Representative>, polars: Option<Representative>) {
    assert!(
        walk.is_none() || walk == polars,
        "the walk says {walk:?}, Polars gives {polars:?}"
    );
}

fn sub(other: Value) -> Value {
    call("Expr.sub", json!({ "other": other }))
}

fn on_a_column(name: &str, method: Value) -> Value {
    expression_from(
        call("polars.col", json!({ "name": { "columns": [name] } })),
        vec![method],
    )
}

fn compare(method: &str, other: Value) -> Value {
    call(method, json!({ "other": other }))
}

#[test]
fn a_numeric_literal_that_fits_the_column_it_is_used_with_gives_what_polars_gives() {
    // The literal adapts to the column: `u8 - 1` is a `UInt8` and `f32 - 1` a `Float32`, a float
    // literal beside integers makes a `Float64`, and a literal in front of the column adapts as one
    // behind it does.
    let cases = [
        (
            on_a_column("u8", sub(integer_literal(1))),
            col("u8") - lit(1),
            Representative::UInt8,
        ),
        (
            on_a_column("f32", sub(integer_literal(1))),
            col("f32") - lit(1),
            Representative::Float32,
        ),
        (
            on_a_column("i8", sub(integer_literal(1))),
            col("i8") - lit(1),
            Representative::Int8,
        ),
        (
            on_a_column("a", sub(integer_literal(1))),
            col("a") - lit(1),
            Representative::Int64,
        ),
        (
            expression_from(
                call("polars.lit", json!({ "value": { "integer": 1 } })),
                vec![sub(column_argument("u8"))],
            ),
            lit(1) - col("u8"),
            Representative::UInt8,
        ),
        (
            on_a_column("u8", sub(float_literal(1.5))),
            col("u8") - lit(1.5),
            Representative::Float64,
        ),
        (
            on_a_column("f32", sub(float_literal(1.5))),
            col("f32") - lit(1.5),
            Representative::Float32,
        ),
        (
            expression_from(
                call("polars.lit", json!({ "value": { "float": 1.5 } })),
                vec![sub(column_argument("u8"))],
            ),
            lit(1.5) - col("u8"),
            Representative::Float64,
        ),
        (
            on_a_column(
                "u8",
                call("Expr.shift", json!({ "fill_value": integer_literal(1) })),
            ),
            col("u8").shift_and_fill(lit(1), lit(1)),
            Representative::UInt8,
        ),
    ];
    for (item, expression, expected) in cases {
        assert_eq!(polars(expression), Some(expected), "what Polars gives");
        assert_eq!(walked(item), Some(expected), "what the walk gives");
    }
}

#[test]
fn a_numeric_literal_raised_to_a_power_or_divided_keeps_the_dtype_polars_gives_it() {
    // A numeric literal in front of `**` is no operand that adapts: `2 ** u8` is an `Int32`, as the
    // literal is alone, and `2 ** f32` a `Float32`, which the exponent decides. A float literal in
    // front of `/` is a `Float64` beside any float, where an integer literal adapts to the
    // float: `1.5 / f32` is a `Float64` and `2 / f32` a `Float32`.
    let number = |value: i64| call("polars.lit", json!({ "value": { "integer": value } }));
    let fractional = |value: f64| call("polars.lit", json!({ "value": { "float": value } }));
    let cases = [
        (
            expression_from(
                number(2),
                vec![call(
                    "Expr.pow",
                    json!({ "exponent": column_argument("u8") }),
                )],
            ),
            lit(2).pow(col("u8")),
            Representative::Int32,
        ),
        (
            expression_from(
                number(2),
                vec![call(
                    "Expr.pow",
                    json!({ "exponent": column_argument("f32") }),
                )],
            ),
            lit(2).pow(col("f32")),
            Representative::Float32,
        ),
        (
            expression_from(
                fractional(1.5),
                vec![call(
                    "Expr.pow",
                    json!({ "exponent": column_argument("u8") }),
                )],
            ),
            lit(1.5).pow(col("u8")),
            Representative::Float64,
        ),
        (
            expression_from(
                fractional(1.5),
                vec![call(
                    "Expr.truediv",
                    json!({ "other": column_argument("f32") }),
                )],
            ),
            lit(1.5).true_div(col("f32")),
            Representative::Float64,
        ),
        (
            expression_from(
                number(2),
                vec![call(
                    "Expr.truediv",
                    json!({ "other": column_argument("f32") }),
                )],
            ),
            lit(2).true_div(col("f32")),
            Representative::Float32,
        ),
        (
            expression_from(
                number(2),
                vec![call(
                    "Expr.truediv",
                    json!({ "other": column_argument("u8") }),
                )],
            ),
            lit(2).true_div(col("u8")),
            Representative::Float64,
        ),
    ];
    for (item, expression, expected) in cases {
        assert_eq!(polars(expression), Some(expected), "what Polars gives");
        assert_eq!(
            walked(item.clone()),
            Some(expected),
            "what the walk gives {item}"
        );
    }
}

/// The dtype class the walk gives after the last method of the item `item` of the parameter
/// `parameter` of the step `entry`, if it knows.
fn walked_in(entry: &str, parameter: &str, item: Value) -> Option<Representative> {
    let request = RequestContext::within(std::time::Duration::from_secs(3600));
    let context = engine_context(&request);
    let text = document(vec![step(
        "s",
        entry,
        json!({ parameter: many(vec![item]) }),
    )]);
    let document = Document::read(&text, TimeZonePolicy::Validate).expect("a document");
    let walk = document.steps()[0]
        .walk(
            0,
            &from_polars_schema(source().schema()),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the in-process engine answers");
    let expression = walk.expressions().last().expect("the item");
    match expression
        .insertion_points()
        .last()
        .copied()
        .flatten()?
        .after()
    {
        After::Value { dtype, .. } => Some(dtype),
        _ => None,
    }
}

#[test]
fn an_integer_raised_to_a_float_is_not_known_where_it_ends_or_is_a_key_and_a_float_it_fits_is() {
    // Polars gives `i8 ** 1.5` the unresolved dtype of the literal, which a select resolves to a
    // `Float64` where it ends and a sort key or a join's key does not: it refuses them for it.
    // The walk says none of them, for a call after it, or another operand of its operation, adapts
    // it.
    let power = || {
        on_a_column(
            "i8",
            call("Expr.pow", json!({ "exponent": float_literal(1.5) })),
        )
    };
    assert_eq!(
        polars(col("i8").pow(lit(1.5))),
        Some(Representative::Float64)
    );
    assert_eq!(walked_in("LazyFrame.select", "exprs", power()), None);
    assert_eq!(walked_in("LazyFrame.sort", "by", power()), None);
    // A float it fits gives no unresolved result: `f32 ** 1.5` is a `Float32` everywhere.
    let float = on_a_column(
        "f32",
        call("Expr.pow", json!({ "exponent": float_literal(1.5) })),
    );
    assert_eq!(
        walked_in("LazyFrame.sort", "by", float),
        Some(Representative::Float32)
    );
}

#[test]
fn an_integer_raised_to_a_float_adapts_to_the_other_operand_and_is_not_said_to_be_a_float64() {
    // The unresolved float that `i8 ** 1.5` is adapts to the other operand as the literal does:
    // `f32 / (i8 ** 1.5)` is a `Float32`, so the dtype of the power is not a `Float64` the walk
    // may say, and it says none.
    let power = col_then(
        "i8",
        vec![call("Expr.pow", json!({ "exponent": float_literal(1.5) }))],
    );
    let item = on_a_column("f32", call("Expr.truediv", json!({ "other": power })));
    let expression = col("f32").true_div(col("i8").pow(lit(1.5)));
    assert_eq!(polars(expression.clone()), Some(Representative::Float32));
    agrees(walked(item), polars(expression));
}

#[test]
fn a_boolean_floor_divided_by_a_float_is_refused_as_polars_refuses_it() {
    let request = RequestContext::within(std::time::Duration::from_secs(3600));
    let context = engine_context(&request);
    // Polars adapts the literal to a Boolean, which it cannot floor divide, though it divides a
    // Boolean by a float literal with an explicit dtype, and takes the integer 1 and the other
    // arithmetic with the literal as they are: `f // 1.5` is refused, `f // 1` and `f * 1.5` are
    // not.
    let refused = |method: &str, number: Value| {
        let item = on_a_column("f", call(method, json!({ "other": number })));
        let text = document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![item]) }),
        )]);
        let document = Document::read(&text, TimeZonePolicy::Validate).expect("a document");
        let walk = document.steps()[0]
            .walk(
                0,
                &from_polars_schema(source().schema()),
                &Inputs::new().facts(context.engine, context.request),
                context.questions(),
            )
            .expect("the in-process engine answers");
        walk.refusal().is_some()
    };
    let runs = |expression: Expr| source().lazy().select([expression]).collect().is_ok();
    assert!(!runs(col("f").floor_div(lit(1.5))));
    assert!(refused("Expr.floordiv", float_literal(1.5)));
    assert!(runs(col("f").floor_div(lit(1))));
    assert!(!refused("Expr.floordiv", integer_literal(1)));
    assert!(runs(col("f") * lit(1.5)));
    assert!(!refused("Expr.mul", float_literal(1.5)));
}

#[test]
fn a_comparison_with_a_numeric_literal_is_a_boolean_whatever_dtype_the_literal_takes() {
    // The result of a comparison does not depend on the dtype of its operand, so it is known
    // beside a column the literal fits and beside one it does not.
    let cases = [
        (
            on_a_column("a", compare("Expr.gt", integer_literal(1))),
            col("a").gt(lit(1)),
        ),
        (
            on_a_column("u8", compare("Expr.gt", integer_literal(300))),
            col("u8").gt(lit(300)),
        ),
        (
            on_a_column("u8", compare("Expr.lt", float_literal(1.5))),
            col("u8").lt(lit(1.5)),
        ),
        (
            on_a_column("f32", compare("Expr.ge", integer_literal(1))),
            col("f32").gt_eq(lit(1)),
        ),
        (
            on_a_column("i8", compare("Expr.eq", integer_literal(1000))),
            col("i8").eq(lit(1000)),
        ),
        (
            on_a_column("f", compare("Expr.ne", integer_literal(1))),
            col("f").neq(lit(1)),
        ),
        (
            expression_from(
                call("polars.lit", json!({ "value": { "integer": 1 } })),
                vec![compare("Expr.gt", column_argument("u8"))],
            ),
            lit(1).gt(col("u8")),
        ),
    ];
    for (item, expression) in cases {
        assert_eq!(polars(expression), Some(Representative::Boolean));
        assert_eq!(walked(item), Some(Representative::Boolean));
    }
}

#[test]
fn an_integer_that_does_not_fit_the_column_is_not_given_the_columns_dtype() {
    // Polars widens the column: `u8 - 300` is a `UInt16`, `u8 - -1` an `Int16` and `i8 - 1000` an
    // `Int16`, which the walk does not say, and it never says the dtype of the column instead.
    let cases = [
        (
            on_a_column("u8", sub(integer_literal(300))),
            col("u8") - lit(300),
            Representative::UInt16,
        ),
        (
            on_a_column("u8", sub(integer_literal(-1))),
            col("u8") - lit(-1),
            Representative::Int16,
        ),
        (
            on_a_column("i8", sub(integer_literal(1000))),
            col("i8") - lit(1000),
            Representative::Int16,
        ),
        (
            expression_from(
                call("polars.lit", json!({ "value": { "integer": 300 } })),
                vec![sub(column_argument("u8"))],
            ),
            lit(300) - col("u8"),
            Representative::UInt16,
        ),
        (
            on_a_column(
                "u8",
                call("Expr.shift", json!({ "fill_value": integer_literal(300) })),
            ),
            col("u8").shift_and_fill(lit(1), lit(300)),
            Representative::UInt16,
        ),
    ];
    for (item, expression, expected) in cases {
        assert_eq!(polars(expression), Some(expected), "what Polars gives");
        assert_eq!(walked(item), None);
    }
}

#[test]
fn what_follows_a_numeric_literal_beside_a_column_is_asked_of_the_tables() {
    let request = RequestContext::within(std::time::Duration::from_secs(3600));
    let context = engine_context(&request);
    // After `u8 - 1` the expression has a `UInt8`, and after `a > 1` a `Boolean`, so what follows
    // is asked: `dt.total_days` takes a duration, and neither is one.
    for (first, polars_item) in [
        (
            sub(integer_literal(1)),
            (col("u8") - lit(1)).dt().total_days(false),
        ),
        (
            compare("Expr.gt", integer_literal(1)),
            col("u8").gt(lit(1)).dt().total_days(false),
        ),
    ] {
        let item = on_a_column("u8", first);
        let item = {
            let mut item = item;
            item["expression"]["methods"]
                .as_array_mut()
                .expect("methods")
                .push(call("Expr.dt.total_days", json!({})));
            item
        };
        let text = document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![item]) }),
        )]);
        let document = Document::read(&text, TimeZonePolicy::Validate).expect("a document");
        let walk = document.steps()[0]
            .walk(
                0,
                &from_polars_schema(source().schema()),
                &Inputs::new().facts(context.engine, context.request),
                context.questions(),
            )
            .expect("the in-process engine answers");
        assert!(
            walk.refusal().is_some(),
            "the walk does not ask what follows the literal"
        );
        assert!(source().lazy().select([polars_item]).collect().is_err());
    }
}

/// Numeric literals without an explicit dtype, each as the document holds it and as Polars does:
/// ones that fit a narrow column and ones that do not, integers and floats.
#[test]
fn a_numeric_literal_among_the_values_of_a_condition_adapts_only_to_what_it_fits() {
    let condition = |then: &str, otherwise: Value| {
        expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![column_argument("f")]) }),
            ),
            vec![
                call("When.then", json!({ "statement": column_argument(then) })),
                call("Then.otherwise", json!({ "statement": otherwise })),
            ],
        )
    };
    // A float literal does not adapt down to integers, and 1000 is no `Int8`.
    let cases = [
        (
            condition("a", float_literal(1.5)),
            when(col("f")).then(col("a")).otherwise(lit(1.5)),
        ),
        (
            condition("i8", integer_literal(1000)),
            when(col("f")).then(col("i8")).otherwise(lit(1000)),
        ),
        // 300 is no `UInt8`, and an integer literal beside a `Float32` is a `Float32`.
        (
            condition("u8", integer_literal(300)),
            when(col("f")).then(col("u8")).otherwise(lit(300)),
        ),
        (
            condition("f32", integer_literal(1)),
            when(col("f")).then(col("f32")).otherwise(lit(1)),
        ),
    ];
    for (item, expression) in cases {
        agrees(walked(item), polars(expression));
    }
}

#[test]
fn a_numeric_literal_that_stands_alone_or_counts_rows_or_adapts_unambiguously_is_still_known() {
    // `lit(1).is_null()` is a Boolean, `shift(1)` leaves the column's dtype, and `0` beside
    // integers is an integer: the engine can say so, and the editor offers what follows.
    let null = expression_from(
        call("polars.lit", json!({ "value": { "integer": 1 } })),
        vec![call("Expr.is_null", json!({}))],
    );
    assert_eq!(walked(null), Some(Representative::Boolean));
    let shifted = expression_from(
        call("polars.col", json!({ "name": { "columns": ["u8"] } })),
        vec![call("Expr.shift", json!({ "n": integer_literal(1) }))],
    );
    assert_eq!(walked(shifted), Some(Representative::UInt8));
    let adapted = expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![column_argument("f")]) }),
        ),
        vec![
            call("When.then", json!({ "statement": column_argument("a") })),
            call("Then.otherwise", json!({ "statement": integer_literal(0) })),
        ],
    );
    assert_eq!(walked(adapted), Some(Representative::Int64));
    assert_eq!(
        polars(when(col("f")).then(col("a")).otherwise(lit(0))),
        Some(Representative::Int64)
    );
}

#[test]
fn a_numeric_literal_that_is_a_conditions_predicate_is_refused_as_polars_refuses_it() {
    let request = RequestContext::within(std::time::Duration::from_secs(3600));
    let context = engine_context(&request);
    let item = expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![integer_literal(1)]) }),
        ),
        vec![
            call("When.then", json!({ "statement": column_argument("a") })),
            call(
                "Then.otherwise",
                json!({ "statement": column_argument("a") }),
            ),
        ],
    );
    let text = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![item]) }),
    )]);
    let document = Document::read(&text, TimeZonePolicy::Validate).expect("a document");
    let walk = document.steps()[0]
        .walk(
            0,
            &from_polars_schema(source().schema()),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the in-process engine answers");
    assert!(
        walk.refusal().is_some(),
        "the walk allows a numeric literal as a predicate"
    );
    // Polars refuses it when it runs.
    let refused = source()
        .lazy()
        .select([when(lit(1)).then(col("a")).otherwise(col("a"))])
        .collect();
    assert!(refused.is_err());
}

#[test]
fn numeric_literals_without_an_explicit_dtype_alone_in_a_condition_have_no_dtype_to_give() {
    // `when(f).then(1).otherwise(1)` holds numeric literals that Polars cannot always resolve: as
    // a key of a sort it refuses it, as the fuzz target found. The walk does not say what it gives.
    let item = expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![column_argument("f")]) }),
        ),
        vec![
            call("When.then", json!({ "statement": integer_literal(1) })),
            call("Then.otherwise", json!({ "statement": integer_literal(2) })),
        ],
    );
    assert_eq!(walked(item), None);
}

#[test]
fn a_condition_with_no_otherwise_that_holds_a_numeric_literal_is_not_known_to_end() {
    let request = RequestContext::within(std::time::Duration::from_secs(3600));
    let context = engine_context(&request);
    // Polars refuses `when(f).then(1)` where it runs, as the fuzz target found, so whether the
    // expression may end in its context is not known, though the tables allow it.
    let item = expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![column_argument("f")]) }),
        ),
        vec![call(
            "When.then",
            json!({ "statement": integer_literal(1) }),
        )],
    );
    let text = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![item]) }),
    )]);
    let read = Document::read(&text, TimeZonePolicy::Validate).expect("a document");
    let walk = read.steps()[0]
        .walk(
            0,
            &from_polars_schema(source().schema()),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the in-process engine answers");
    let expression = walk.expressions().last().expect("the item");
    assert_eq!(
        expression.ending(),
        Some(&Ending::NotKnown(Unknown::TheResultsDtype))
    );
    // With a value of an explicit dtype, the tables are not contradicted: it may end.
    let literal_with_dtype = expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![column_argument("f")]) }),
        ),
        vec![call(
            "When.then",
            json!({ "statement": column_argument("a") }),
        )],
    );
    let text = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![literal_with_dtype]) }),
    )]);
    let read = Document::read(&text, TimeZonePolicy::Validate).expect("a document");
    let walk = read.steps()[0]
        .walk(
            0,
            &from_polars_schema(source().schema()),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the in-process engine answers");
    assert_ne!(
        walk.expressions().last().expect("the item").ending(),
        Some(&Ending::NotKnown(Unknown::TheResultsDtype))
    );
}
