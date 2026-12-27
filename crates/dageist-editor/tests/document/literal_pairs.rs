//! What the walk says of a call that follows a numeric literal without an explicit dtype and is
//! given another one, of such a literal through a call with no argument, and of a condition of such
//! literals.
//!
//! Each expected dtype after a call is what `collect_schema` of Python Polars 2.2.0 gives for the
//! same expression up to that position, in a select of a table with the columns `u8` (`UInt8`),
//! `i8` (`Int8`), `f32` (`Float32`), `f64` (`Float64`), `s` (`String`), `b` (`Boolean`), `d`
//! (`Date`) and `st` (a struct of the `Int64` field `x`). At the position of a literal that a
//! method with an operand follows, it is the dtype that the literal takes beside that operand.

use dageist_catalog::allowed::Representative::{
    self, Boolean, Float32, Float64, Int8, Int32, String as Text, UInt8,
};
use dageist_editor::allowed::After;
use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::{Dtype, Field, Inputs, RefusalSource, Rule, Segment, TimeZonePolicy};
use serde_json::{Value, json};

use crate::support::{
    RequestContext, call, column_argument, document, engine_context, expression_from, grouping,
    many, schema, step,
};

/// A numeric literal without an explicit dtype.
fn literal(value: &Value) -> Value {
    let value = if value.is_f64() {
        json!({ "float": value })
    } else {
        json!({ "integer": value })
    };
    call("polars.lit", json!({ "value": value }))
}

/// The call of the method `name` with the literal `value` as its operand.
fn given(name: &str, parameter: &str, value: &Value) -> Value {
    call(
        &format!("Expr.{name}"),
        json!({ parameter: expression_from(literal(value), Vec::new()) }),
    )
}

/// The call that adds the column `name`.
fn plus_column(name: &str) -> Value {
    call("Expr.add", json!({ "other": column_argument(name) }))
}

/// The walk of the document of the one step `written`.
fn walk_of(written: Value) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    Document::read(&document(vec![written]), TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .walk(
            0,
            &schema([
                ("u8", Dtype::UInt8),
                ("i8", Dtype::Int8),
                ("f32", Dtype::Float32),
                ("f64", Dtype::Float64),
                ("s", Dtype::String),
                ("b", Dtype::Boolean),
                ("d", Dtype::Date),
                ("st", Dtype::Struct(vec![Field::new("x", Dtype::Int64)])),
            ]),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the in-process engine answers")
}

/// The class at each position of the one expression of a select, after its root and after each of
/// its methods, and `None` where the walk does not know it.
fn classes(root: Value, methods: Vec<Value>) -> Vec<Option<Representative>> {
    let walk = walk_of(step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression_from(root, methods)]) }),
    ));
    walk.expressions()
        .iter()
        .find(|expression| {
            expression.location().path()
                == [Segment::Parameter("exprs".to_owned()), Segment::Item(0)]
        })
        .expect("the item of the select")
        .insertion_points()
        .iter()
        .map(|insertion_point| match insertion_point.as_ref()?.after() {
            After::Value { dtype, .. } => Some(dtype),
            _ => None,
        })
        .collect()
}

#[test]
fn both_positions_of_a_call_of_two_literals_are_known() {
    let int = json!(1);
    let float = json!(1.5);
    for (first, method, parameter, second, expected) in [
        (&int, "truediv", "other", &int, [Int32, Float64]),
        (&int, "add", "other", &int, [Int32, Int32]),
        (&int, "add", "other", &float, [Float64, Float64]),
        (&int, "pow", "exponent", &int, [Int32, Int32]),
        (&int, "eq", "other", &int, [Int32, Boolean]),
    ] {
        assert_eq!(
            classes(literal(first), vec![given(method, parameter, second)]),
            expected.map(Some),
            "{first}.{method}({second})"
        );
    }
}

#[test]
fn what_a_call_of_two_literals_gives_adapts_to_a_column_as_a_literal_does() {
    // Two integers of one sign need the dtype of the one farther from zero. A negative and a
    // positive one need a signed dtype that holds both: -1 and 200 need an `Int16`.
    for (first, method, second, column, own, beside) in [
        (json!(1), "add", json!(2), "u8", Int32, UInt8),
        (json!(1), "add", json!(2), "i8", Int32, Int8),
        (json!(1), "mul", json!(1.5), "f32", Float64, Float32),
    ] {
        let methods = vec![given(method, "other", &second), plus_column(column)];
        let found = classes(literal(&first), methods);
        assert_eq!(
            found[1..],
            [Some(own), Some(beside)],
            "{first}.{method}({second}) beside {column}"
        );
    }
    // The walk does not say what a literal gives beside a column that cannot hold it, and neither
    // does it for a pair, whose own dtype it still says.
    let methods = vec![given("add", "other", &json!(200)), plus_column("i8")];
    assert_eq!(
        classes(literal(&json!(-1)), methods),
        [Some(Int32), Some(Int32), None]
    );
}

#[test]
fn a_division_a_logarithm_of_x_a_fill_and_a_cumulative_sum_settle_the_literals() {
    for (methods, expected) in [
        (
            vec![given("x_log_y", "y", &json!(1.5)), plus_column("f32")],
            [Some(Float64), Some(Float64)],
        ),
        (
            vec![given("truediv", "other", &json!(2)), plus_column("f32")],
            [Some(Float64), Some(Float64)],
        ),
        (
            vec![given("fill_null", "value", &json!(2)), plus_column("i8")],
            [Some(Int32), Some(Int32)],
        ),
        (
            vec![call("Expr.cum_sum", json!({})), plus_column("u8")],
            [Some(Int32), Some(Int32)],
        ),
    ] {
        assert_eq!(classes(literal(&json!(1)), methods)[1..], expected);
    }
}

#[test]
fn a_literal_through_a_call_that_keeps_it_adapts_to_a_column() {
    for name in ["abs", "neg", "reverse"] {
        let methods = vec![call(&format!("Expr.{name}"), json!({})), plus_column("u8")];
        assert_eq!(
            classes(literal(&json!(1)), methods)[1..],
            [Some(Int32), Some(UInt8)],
            "{name}"
        );
    }
}

#[test]
fn an_integer_raised_to_a_float_or_its_logarithm_to_one_is_a_float_literal() {
    for (method, parameter) in [("pow", "exponent"), ("log", "base")] {
        let methods = vec![given(method, parameter, &json!(1.5)), plus_column("f32")];
        assert_eq!(
            classes(literal(&json!(1)), methods)[1..],
            [Some(Float64), Some(Float32)],
            "{method}"
        );
    }
}

#[test]
fn a_literal_keeps_its_dtype_beside_a_typed_bound_and_a_typed_exponent() {
    let typed = || {
        expression_from(
            call(
                "polars.lit",
                json!({ "value": { "integer": 1 }, "dtype": { "dtype": "Int8" } }),
            ),
            Vec::new(),
        )
    };
    let clip = call(
        "Expr.clip",
        json!({ "lower_bound": typed(), "upper_bound": typed() }),
    );
    let power = call("Expr.pow", json!({ "exponent": typed() }));
    for (value, method, column, expected) in [
        (json!(1.5), clip, "f32", [Float64, Float32]),
        (json!(2), power, "u8", [Int32, UInt8]),
    ] {
        assert_eq!(
            classes(literal(&value), vec![method, plus_column(column)])[1..],
            expected.map(Some),
            "{value}"
        );
    }
}

#[test]
fn what_a_call_gives_of_a_literal_has_its_own_dtype_beside_a_string() {
    let filled = call("Expr.fill_null", json!({ "value": column_argument("s") }));
    let absolute = call("Expr.abs", json!({}));
    assert_eq!(
        classes(literal(&json!(1)), vec![absolute, filled]),
        [Some(Int32), Some(Int32), Some(Text)]
    );
}

#[test]
fn a_fill_of_nan_after_a_call_of_literals_is_told_where_the_literals_do_not_take_its_dtype() {
    // Polars gives each literal the dtype of a `Float32` fill, and the integer 1 also that of a
    // `UInt8` or an `Int8` fill. The walk does not tell these, as for the literal alone.
    for (value, fill, expected) in [
        (json!(1.5), "f32", None),
        (json!(1.5), "u8", Some(Float64)),
        (json!(1.5), "i8", Some(Float64)),
        (json!(1), "u8", None),
        (json!(1), "i8", None),
        (json!(1), "f32", None),
        (json!(1), "f64", Some(Float64)),
        (json!(1.5), "f64", Some(Float64)),
    ] {
        let filled = call("Expr.fill_nan", json!({ "value": column_argument(fill) }));
        for before in [
            given("add", "other", &json!(1)),
            call("Expr.abs", json!({})),
        ] {
            assert_eq!(
                classes(literal(&value), vec![before, filled.clone()])[2],
                expected,
                "{value} filled by {fill}"
            );
        }
    }
}

#[test]
fn a_shift_of_literals_filled_with_more_than_one_date_is_refused() {
    // Polars takes one value as the fill.
    let filled = call(
        "Expr.shift",
        json!({ "n": literal_argument(&json!(1)), "fill_value": column_argument("d") }),
    );
    for before in [
        given("add", "other", &json!(1)),
        call("Expr.abs", json!({})),
    ] {
        let expression = expression_from(literal(&json!(1)), vec![before, filled.clone()]);
        let walk = walk_of(step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression]) }),
        ));
        assert_eq!(
            walk.refusal().map(|refusal| refusal.refusal().source()),
            Some(RefusalSource::Rule(Rule::ParameterTakesOneValue))
        );
    }
}

#[test]
fn what_a_call_gives_of_literals_has_no_dtype_beside_a_date() {
    // Polars gives a shift filled with a date no dtype in its schema, and finds no supertype for a
    // search.
    let filled = call(
        "Expr.shift",
        json!({ "n": literal_argument(&json!(1)), "fill_value": date_argument() }),
    );
    let searched = call("Expr.search_sorted", json!({ "element": date_argument() }));
    for method in [filled, searched] {
        let after_a_call = vec![given("add", "other", &json!(1)), method.clone()];
        assert_eq!(
            classes(literal(&json!(1)), after_a_call)[2],
            None,
            "{method}"
        );
        let after_a_condition = vec![
            call(
                "When.then",
                json!({ "statement": literal_argument(&json!(1)) }),
            ),
            call(
                "Then.otherwise",
                json!({ "statement": literal_argument(&json!(2)) }),
            ),
            method.clone(),
        ];
        assert_eq!(classes(when_b(), after_a_condition)[3], None, "{method}");
    }
    let sum = call(
        "Expr.search_sorted",
        json!({ "element": sum_with_one(&json!(1)) }),
    );
    let date = call("polars.col", json!({ "name": { "columns": ["d"] } }));
    assert_eq!(classes(date, vec![sum])[1], None);
}

/// The first value of the column `d`, a `Date`.
fn date_argument() -> Value {
    expression_from(
        call("polars.col", json!({ "name": { "columns": ["d"] } })),
        vec![call("Expr.first", json!({}))],
    )
}

#[test]
fn a_literal_between_two_bounds_of_one_dtype_adapts_to_it() {
    let between = call(
        "Expr.is_between",
        json!({ "lower_bound": column_argument("u8"), "upper_bound": column_argument("u8") }),
    );
    assert_eq!(
        classes(literal(&json!(1)), vec![between]),
        [Some(UInt8), Some(Boolean)]
    );
}

/// The sum of the numeric literal `value` and 1, neither with an explicit dtype, as an argument.
fn sum_with_one(value: &Value) -> Value {
    expression_from(literal(value), vec![given("add", "other", &json!(1))])
}

#[test]
fn a_condition_of_such_literals_gives_one_that_adapts_to_a_column() {
    for (second, column, own, beside) in [
        (sum_with_one(&json!(1)), "u8", Int32, UInt8),
        (sum_with_one(&json!(1.5)), "f32", Float64, Float32),
    ] {
        let root = call(
            "polars.when",
            json!({ "predicates": many(vec![column_argument("b")]) }),
        );
        let methods = vec![
            call("When.then", json!({ "statement": sum_with_one(&json!(1)) })),
            call("Then.otherwise", json!({ "statement": second })),
            plus_column(column),
        ];
        assert_eq!(classes(root, methods)[2..], [Some(own), Some(beside)]);
    }
}

#[test]
fn a_float_literal_beside_a_boolean_is_one_still_and_an_integer_is_settled() {
    for (value, column, own, beside) in [
        (json!(1.5), "f32", Float64, Float32),
        (json!(1), "u8", Int32, Int32),
    ] {
        let after = vec![
            given("add", "other", &json!(1)),
            plus_column("b"),
            plus_column(column),
        ];
        assert_eq!(
            classes(literal(&value), after)[2..],
            [Some(own), Some(beside)],
            "{value} before the Boolean"
        );
        let before = vec![
            call("Expr.add", json!({ "other": sum_with_one(&value) })),
            plus_column(column),
        ];
        assert_eq!(
            classes(
                call("polars.col", json!({ "name": { "columns": ["b"] } })),
                before
            )[1..],
            [Some(own), Some(beside)],
            "{value} after the Boolean"
        );
    }
}

/// The root of a condition on the column `b`.
fn when_b() -> Value {
    let predicates = many(vec![column_argument("b")]);
    call("polars.when", json!({ "predicates": predicates }))
}

/// A numeric literal without an explicit dtype as an argument.
fn literal_argument(value: &Value) -> Value {
    expression_from(literal(value), Vec::new())
}

#[test]
fn a_mixed_condition_that_a_group_cannot_end_with_stays_refused() {
    // Polars refuses a list for each group as the predicate of a `having`.
    let one = literal_argument(&json!(1));
    let then_one = call("When.then", json!({ "statement": one }));
    let b = json!({ "statement": column_argument("b") });
    let predicates = json!({ "predicates": many(vec![column_argument("b")]) });
    for goes_on in [
        vec![call("Then.otherwise", b.clone())],
        vec![call("Then.when", predicates), call("ChainedWhen.then", b)],
    ] {
        let methods = [vec![then_one.clone()], goes_on].concat();
        let condition = expression_from(when_b(), methods);
        let walk = walk_of(grouping(
            "s",
            json!({ "by": many(vec![column_argument("i8")]) }),
            vec![
                call(
                    "LazyGroupBy.having",
                    json!({ "predicates": many(vec![condition]) }),
                ),
                call("LazyGroupBy.len", json!({})),
            ],
        ));
        assert_eq!(
            walk.refusal().map(|refusal| refusal.refusal().source()),
            Some(RefusalSource::Rule(Rule::HavingGivesOneValue))
        );
    }
}

#[test]
fn a_condition_of_a_literal_and_a_column_is_looked_up_in_as_a_value_with_a_dtype() {
    // Polars' in-memory engine and streaming engine look an `Int8` up in the list of the condition
    // with the column. On a table with rows, both refuse the list of the condition of two literals.
    for (second, refusal) in [
        (column_argument("i8"), None),
        (
            literal_argument(&json!(2)),
            Some(RefusalSource::Rule(Rule::LookupListIsTyped)),
        ),
    ] {
        let one = literal_argument(&json!(1));
        let list = expression_from(
            when_b(),
            vec![
                call("When.then", json!({ "statement": one })),
                call("Then.otherwise", json!({ "statement": second })),
                call("Expr.implode", json!({})),
            ],
        );
        let column = call("polars.col", json!({ "name": { "columns": ["i8"] } }));
        let looked_up = call("Expr.is_in", json!({ "other": list }));
        let walk = walk_of(step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression_from(column, vec![looked_up])]) }),
        ));
        assert_eq!(
            walk.refusal().map(|refusal| refusal.refusal().source()),
            refusal
        );
    }
}

#[test]
fn a_condition_of_a_struct_of_a_literal_is_no_literal_as_a_fill() {
    // Polars' in-memory engine and streaming engine fill the struct with each of these conditions.
    let named = call("Expr.alias", json!({ "name": { "string": "x" } }));
    let field = expression_from(literal(&json!(1)), vec![named]);
    let held = call("polars.struct", json!({ "exprs": many(vec![field]) }));
    let held = expression_from(held, Vec::new());
    let null = json!({ "value": { "boolean": null } });
    let null = expression_from(call("polars.lit", null), Vec::new());
    let always = json!({ "value": { "boolean": true } });
    let always = expression_from(call("polars.lit", always), Vec::new());
    let condition = |first: &Value, second: &Value| {
        expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![always.clone()]) }),
            ),
            vec![
                call("When.then", json!({ "statement": first })),
                call("Then.otherwise", json!({ "statement": second })),
            ],
        )
    };
    let nested = condition(&held, &null);
    for filled in [
        &nested,
        &condition(&null, &held),
        &condition(&nested, &null),
    ] {
        let shift = call(
            "Expr.shift",
            json!({ "n": literal_argument(&json!(1)), "fill_value": filled }),
        );
        let column = call("polars.col", json!({ "name": { "columns": ["st"] } }));
        let walk = walk_of(step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression_from(column, vec![shift])]) }),
        ));
        assert_eq!(walk.refusal().map(|refusal| format!("{refusal:?}")), None);
    }
}
