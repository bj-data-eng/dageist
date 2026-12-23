//! What the walk says of the seven functions that count the rows, gather expressions into a list or
//! an array, write a string from them, and give the indices where a condition holds or the order
//! the rows would take: the dtype and the number of values each gives, the refusals that are its
//! own, and the name it gives its column. The expected values are what Python Polars 2.2.0 gives;
//! the engine-fuzz grids hold the same calls to Polars cell by cell.

use crate::support::{
    FixtureEngine, RequestContext, call, col_then, column_argument, document, engine_context,
    expression_from, integer_literal, many, schema, step,
};
use dageist_catalog::allowed::{Count, Representative, ResultLength};
use dageist_editor::allowed::{After, Ending};
use dageist_editor::document::{Document, Walk, WalkedExpression};
use dageist_engine_contract::polars::LiteralError;
use dageist_engine_contract::{
    DocumentDtype, Dtype, Field, Inputs, LiteralValue, RefusalSource, Scalar, ScalarValue, Schema,
    Segment, TimeUnit, TimeZonePolicy,
};
use serde_json::{Value, json};

fn datetime(unit: TimeUnit) -> Dtype {
    Dtype::Datetime(unit, None)
}

fn source() -> Schema {
    schema([
        ("a", Dtype::Int64),
        ("x", Dtype::Float64),
        ("b", Dtype::String),
        ("f", Dtype::Boolean),
        ("t_ms", Dtype::Datetime(TimeUnit::Milliseconds, None)),
        ("t_us", Dtype::Datetime(TimeUnit::Microseconds, None)),
        ("r2", Dtype::Array(Box::new(Dtype::Int64), 2)),
        ("r3", Dtype::Array(Box::new(Dtype::Int64), 3)),
        ("r4", Dtype::Array(Box::new(Dtype::Int64), 4)),
        (
            "l_ms",
            Dtype::List(Box::new(datetime(TimeUnit::Milliseconds))),
        ),
        (
            "l_us",
            Dtype::List(Box::new(datetime(TimeUnit::Microseconds))),
        ),
        ("l_date", Dtype::List(Box::new(Dtype::Date))),
        (
            "m_ms",
            Dtype::Array(Box::new(datetime(TimeUnit::Milliseconds)), 2),
        ),
        (
            "m_us",
            Dtype::Array(Box::new(datetime(TimeUnit::Microseconds)), 2),
        ),
        (
            "m_us3",
            Dtype::Array(Box::new(datetime(TimeUnit::Microseconds)), 3),
        ),
        (
            "s",
            Dtype::Struct(
                ["len", "literal", "a", "f"]
                    .map(|name| Field::new(name, Dtype::Int64))
                    .to_vec(),
            ),
        ),
    ])
}

/// The walk of a select of `items` over the table.
fn select_of(items: Vec<Value>) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    Document::read(
        &document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(items) }),
        )]),
        TimeZonePolicy::Validate,
    )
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

/// The walk of a select of the one function `function` given `arguments`.
fn selecting(function: &str, arguments: Value) -> Walk {
    select_of(vec![expression_from(call(function, arguments), vec![])])
}

/// The arguments of a function that takes a first expression and more.
fn first_and_more(expressions: Vec<Value>) -> Value {
    let mut expressions = expressions.into_iter();
    let first = expressions.next().expect("a first expression");
    json!({ "exprs": first, "more_exprs": many(expressions.collect()) })
}

fn gathering(function: &str, columns: &[&str]) -> Walk {
    selecting(
        function,
        first_and_more(columns.iter().map(|name| column_argument(name)).collect()),
    )
}

/// The `at`th item of the select.
fn item(walk: &Walk, at: usize) -> &WalkedExpression {
    let path = [Segment::Parameter("exprs".to_owned()), Segment::Item(at)];
    walk.expressions()
        .iter()
        .find(|expression| expression.location().path() == path)
        .unwrap_or_else(|| panic!("no item {at}"))
}

/// What the item stands after: its dtype's class and how many values it is.
fn after_of(walk: &Walk) -> After {
    item(walk, 0)
        .insertion_points()
        .last()
        .copied()
        .flatten()
        .expect("an insertion point after the last call")
        .after()
}

fn after(dtype: Representative, result_length: ResultLength) -> After {
    After::Value {
        dtype,
        result_length,
    }
}

/// The dtype in full that the walk gives the call, where it is known.
fn dtype_given(walk: &Walk) -> Option<Dtype> {
    item(walk, 0)
        .calls()
        .first()?
        .verdict()?
        .allowance()?
        .result()?
        .dtype()
        .cloned()
}

fn refused_by(walk: &Walk) -> Option<&'static str> {
    walk.refusal()
        .map(|walked| match walked.refusal().source() {
            RefusalSource::Rule(rule) => rule.name(),
            RefusalSource::Polars(_) => "polars",
            _ => "another source",
        })
}

fn array_of(width: usize) -> Dtype {
    Dtype::Array(Box::new(Dtype::Int64), width)
}

#[test]
fn the_count_of_the_rows_is_a_scalar_of_the_index_dtype() {
    // Python Polars 2.2.0: `pl.len()` is one `UInt32` of the table of any number of rows.
    let walk = selecting("polars.len", json!({}));
    assert_eq!(walk.refusal(), None);
    assert_eq!(
        after_of(&walk),
        after(Representative::UInt32, ResultLength::Scalar)
    );
    assert_eq!(dtype_given(&walk), Some(Dtype::UInt32));
    assert_eq!(item(&walk, 0).ending(), Some(&Ending::Allowed));
}

#[test]
fn the_indices_where_a_condition_holds_are_a_count_of_the_index_dtype() {
    // Python Polars 2.2.0: `pl.arg_where(f)` is the indices of the true rows, `UInt32`, and as few
    // as the rows the condition is; the condition `f.head(2)` is two values, so they are two at
    // most, and a scalar condition (here `a.sum() > 1`) at most one.
    let walk = selecting(
        "polars.arg_where",
        json!({ "condition": column_argument("f") }),
    );
    assert_eq!(walk.refusal(), None);
    assert_eq!(
        after_of(&walk),
        after(Representative::UInt32, ResultLength::Counted)
    );
    assert_eq!(item(&walk, 0).count(), Some(Count::NotKnown));

    let two = selecting(
        "polars.arg_where",
        json!({ "condition": col_then("f", vec![call("Expr.head", json!({ "n": integer_literal(2) }))]) }),
    );
    assert_eq!(two.refusal(), None);
    assert_eq!(item(&two, 0).count(), Some(Count::AtMost(2)));

    let one = selecting(
        "polars.arg_where",
        json!({ "condition": col_then("f", vec![call("Expr.any", json!({}))]) }),
    );
    assert_eq!(one.refusal(), None);
    assert_eq!(item(&one, 0).count(), Some(Count::AtMost(1)));
}

#[test]
fn an_index_of_the_rows_is_a_value_for_each_row_whatever_the_keys_are() {
    // Python Polars 2.2.0: `pl.arg_sort_by("a", "x")` is one `UInt32` for each of the table's rows.
    let walk = gathering("polars.arg_sort_by", &["a", "x"]);
    assert_eq!(walk.refusal(), None);
    assert_eq!(
        after_of(&walk),
        after(Representative::UInt32, ResultLength::FrameLength)
    );
    // A key of a count of the values is not as many as the rows, and the select refuses it.
    let counted = selecting(
        "polars.arg_sort_by",
        first_and_more(vec![col_then(
            "a",
            vec![call("Expr.head", json!({ "n": integer_literal(2) }))],
        )]),
    );
    assert!(counted.refusal().is_some());
}

#[test]
fn an_array_gathered_is_as_wide_as_all_that_is_gathered_into_it() {
    // Python Polars 2.2.0: `pl.concat_arr("r3", "r4")` is `Array(Int64, 7)`, `("a", "a")`
    // `Array(Int64, 2)` and `("a", "r3")` `Array(Int64, 4)`, `("r2", "r3", "r4")` `Array(Int64,
    // 9)`: an array adds its width, any other value one.
    for (columns, width) in [
        (vec!["r3", "r4"], 7),
        (vec!["a", "a"], 2),
        (vec!["a", "r3"], 4),
        (vec!["r2", "r3", "r4"], 9),
        (vec!["a", "a", "a"], 3),
    ] {
        let walk = gathering("polars.concat_arr", &columns);
        assert_eq!(walk.refusal(), None, "{columns:?}");
        assert_eq!(dtype_given(&walk), Some(array_of(width)), "{columns:?}");
        assert_eq!(
            after_of(&walk),
            after(
                Representative::Array(dageist_catalog::allowed::Inner::Int64),
                ResultLength::FrameLength
            ),
            "{columns:?}"
        );
    }
}

#[test]
fn an_array_is_gathered_of_one_dtype_to_the_unit_and_an_integer_beside_a_float_is_refused() {
    // Python Polars 2.2.0: `pl.concat_arr("a", "x")` is refused for dtypes with no supertype,
    // and so are `Datetime` values of two units, which the classes of the tables do not tell apart.
    // Of two classes the tables measured the refusal, which Polars gives; of one class of two
    // units the rule is the walk's own.
    for columns in [vec!["a", "x"], vec!["a", "b"]] {
        let walk = gathering("polars.concat_arr", &columns);
        assert_eq!(refused_by(&walk), Some("polars"), "{columns:?}");
    }
    let units = gathering("polars.concat_arr", &["t_ms", "t_us"]);
    assert_eq!(refused_by(&units), Some("concat-arr-meets-one-dtype"));
    let same = gathering("polars.concat_arr", &["t_ms", "t_ms"]);
    assert_eq!(same.refusal(), None);
    assert_eq!(
        dtype_given(&same),
        Some(Dtype::Array(
            Box::new(Dtype::Datetime(TimeUnit::Milliseconds, None)),
            2
        ))
    );
}

#[test]
fn a_list_gathered_has_the_supertype_of_its_expressions_as_its_inner_dtype() {
    // Python Polars 2.2.0: `pl.concat_list("a", "x")` is `List(Float64)`, `("a", "a")`
    // `List(Int64)`, `("t_ms", "t_us")` `List(Datetime("ms"))`, the coarser unit, and `("r3",
    // "r3")` `List(Array(Int64, 3))`.
    let ints = gathering("polars.concat_list", &["a", "a"]);
    assert_eq!(ints.refusal(), None);
    assert_eq!(
        after_of(&ints),
        after(
            Representative::List(dageist_catalog::allowed::Inner::Int64),
            ResultLength::FrameLength
        )
    );
    let floats = gathering("polars.concat_list", &["a", "x"]);
    assert_eq!(floats.refusal(), None);
    assert_eq!(
        after_of(&floats),
        after(
            Representative::List(dageist_catalog::allowed::Inner::Float64),
            ResultLength::FrameLength
        )
    );
    let datetimes = gathering("polars.concat_list", &["t_ms", "t_us"]);
    assert_eq!(
        dtype_given(&datetimes),
        Some(Dtype::List(Box::new(Dtype::Datetime(
            TimeUnit::Milliseconds,
            None
        ))))
    );
    let arrays = gathering("polars.concat_list", &["r3", "r3"]);
    assert_eq!(
        dtype_given(&arrays),
        Some(Dtype::List(Box::new(array_of(3))))
    );
}

#[test]
fn a_list_gathered_of_list_literals_holds_what_they_hold() {
    // Python Polars 2.2.0: `pl.concat_list(pl.lit([1, 2]), pl.lit([3]))` is `List(Int64)`.
    let literal_with_dtype = |values: Vec<Value>| {
        expression_from(call("polars.lit", json!({ "value": many(values) })), vec![])
    };
    let walk = selecting(
        "polars.concat_list",
        first_and_more(vec![
            literal_with_dtype(vec![json!({ "integer": 1 }), json!({ "integer": 2 })]),
            literal_with_dtype(vec![json!({ "integer": 3 })]),
        ]),
    );
    assert_eq!(walk.refusal(), None);
    assert_eq!(
        dtype_given(&walk),
        Some(Dtype::List(Box::new(Dtype::Int64)))
    );
}

#[test]
fn an_array_is_gathered_of_one_unit_at_every_depth() {
    // Python Polars 2.2.0, the in-memory and the streaming engine, with rows and without:
    // `pl.concat_arr` of an array of `Datetime` values in milliseconds beside one in microseconds
    // is refused for "dtype mismatch", and so is an array beside a `Datetime` of another unit than
    // its elements, where two of one unit are an array as wide as both, and lists of `Datetime`
    // values in two units (`l_ms` beside `l_us`), which hold the `Datetime` values one depth
    // deeper.
    for columns in [
        vec!["m_ms", "m_us"],
        vec!["m_ms", "t_us"],
        vec!["l_ms", "l_us"],
        vec!["l_us", "l_ms"],
    ] {
        let walk = gathering("polars.concat_arr", &columns);
        assert_eq!(
            refused_by(&walk),
            Some("concat-arr-meets-one-dtype"),
            "{columns:?}"
        );
    }
    let same = gathering("polars.concat_arr", &["m_ms", "m_ms"]);
    assert_eq!(same.refusal(), None);
    assert_eq!(
        dtype_given(&same),
        Some(Dtype::Array(Box::new(datetime(TimeUnit::Milliseconds)), 4))
    );
    let lists = gathering("polars.concat_arr", &["l_ms", "l_ms"]);
    assert_eq!(lists.refusal(), None);
    assert_eq!(
        dtype_given(&lists),
        Some(Dtype::Array(
            Box::new(Dtype::List(Box::new(datetime(TimeUnit::Milliseconds)))),
            2
        ))
    );
    let beside = gathering("polars.concat_arr", &["m_ms", "t_ms"]);
    assert_eq!(beside.refusal(), None);
    assert_eq!(
        dtype_given(&beside),
        Some(Dtype::Array(Box::new(datetime(TimeUnit::Milliseconds)), 3))
    );
}

#[test]
fn a_list_gathers_the_coarser_unit_of_the_datetimes_inside_what_it_gathers() {
    // Python Polars 2.2.0: `pl.concat_list` of a list of `Datetime` values in milliseconds beside
    // one in microseconds is `List(Datetime("ms"))`, of arrays of them
    // `List(Array(Datetime("ms"), 2))`, of a list of dates beside a list of `Datetime` values
    // `List(Datetime("ms"))`.
    let ms = || Dtype::List(Box::new(datetime(TimeUnit::Milliseconds)));
    for columns in [
        vec!["l_ms", "l_us"],
        vec!["l_us", "l_ms"],
        vec!["l_date", "l_ms"],
    ] {
        let walk = gathering("polars.concat_list", &columns);
        assert_eq!(walk.refusal(), None, "{columns:?}");
        assert_eq!(dtype_given(&walk), Some(ms()), "{columns:?}");
    }
    let arrays = gathering("polars.concat_list", &["m_ms", "m_us"]);
    assert_eq!(
        dtype_given(&arrays),
        Some(Dtype::List(Box::new(Dtype::Array(
            Box::new(datetime(TimeUnit::Milliseconds)),
            2
        ))))
    );
    // Arrays of two widths have no one dtype, which the walk does not tell.
    let widths = gathering("polars.concat_list", &["m_us", "m_us3"]);
    assert_eq!(widths.refusal(), None);
    assert!(widths.not_known().is_some());
}

#[test]
fn a_list_of_arrays_of_two_widths_is_one_the_walk_cannot_tell() {
    let walk = gathering("polars.concat_list", &["r3", "r4"]);
    assert_eq!(walk.refusal(), None);
    assert!(walk.not_known().is_some());
}

#[test]
fn a_list_collects_each_value_as_one_element_in_the_supertype_of_them() {
    // Python Polars 2.2.0: `pl.list("l_ms", "l_us")` is `List(List(Datetime("ms")))`,
    // `pl.list("t_ms", "t_us")` `List(Datetime("ms"))`, `pl.list("r3", "r4")`, arrays of two
    // widths, is `List(List(Int64))`, and `pl.list("s", "s")` `List(Struct)` with the fields of
    // `s`. A list is one element.
    let listed = |element: Dtype| Some(Dtype::List(Box::new(element)));
    let list_of = |element: Dtype| Dtype::List(Box::new(element));
    let lists = gathering("polars.list", &["l_ms", "l_us"]);
    assert_eq!(lists.refusal(), None);
    assert_eq!(
        dtype_given(&lists),
        listed(list_of(datetime(TimeUnit::Milliseconds)))
    );
    assert_eq!(
        dtype_given(&gathering("polars.list", &["t_ms", "t_us"])),
        listed(datetime(TimeUnit::Milliseconds))
    );
    let widths = gathering("polars.list", &["r3", "r4"]);
    assert_eq!(widths.refusal(), None);
    assert_eq!(widths.not_known(), None);
    assert_eq!(dtype_given(&widths), listed(list_of(Dtype::Int64)));
    let structs = gathering("polars.list", &["s", "s"]);
    assert_eq!(structs.refusal(), None);
    assert_eq!(
        dtype_given(&structs),
        listed(source().get("s").expect("the struct").clone())
    );
}

#[test]
fn a_list_of_a_literal_without_a_dtype_is_one_the_walk_cannot_tell() {
    // Python Polars 2.2.0: `pl.list("i8", pl.lit(1))` resolves as `List(Int8)` and gives
    // `List(Int32)` in its rows (#227).
    let literal = expression_from(
        call("polars.lit", json!({ "value": { "integer": 100 } })),
        vec![],
    );
    let walk = selecting("polars.list", first_and_more(vec![literal]));
    assert_eq!(walk.refusal(), None);
    assert!(walk.not_known().is_some());
}

#[test]
fn a_value_of_literals_is_not_looked_up_in_a_list_of_literals_without_a_dtype() {
    // Python Polars 2.2.0 panics where `pl.lit(1).is_in(pl.list(pl.lit(1), pl.lit(2)))` resolves
    // its schema, which `lookup-list-is-typed` refuses; a list of a column is looked up in.
    let literal = |value: i64| {
        expression_from(
            call("polars.lit", json!({ "value": { "integer": value } })),
            vec![],
        )
    };
    let looked_up_in = |listed: Vec<Value>| {
        select_of(vec![expression_from(
            call("polars.lit", json!({ "value": { "integer": 1 } })),
            vec![call(
                "Expr.is_in",
                json!({ "other": expression_from(call("polars.list", first_and_more(listed)), vec![]) }),
            )],
        )])
    };
    assert_eq!(
        refused_by(&looked_up_in(vec![literal(1), literal(2)])),
        Some("lookup-list-is-typed")
    );
    assert_eq!(
        looked_up_in(vec![literal(1), column_argument("a")]).refusal(),
        None
    );
}

/// The walk of a select of `receiver` repeated by `by` and then by `after`.
fn repeated(receiver: &str, by: Value, after: Vec<Value>) -> Walk {
    let mut methods = vec![call("Expr.repeat_by", json!({ "by": by }))];
    methods.extend(after);
    select_of(vec![col_then(receiver, methods)])
}

fn literal(value: Value, dtype: Option<&str>) -> Value {
    let mut arguments = json!({ "value": value });
    if let Some(word) = dtype {
        arguments["dtype"] = json!({ "dtype": word });
    }
    expression_from(call("polars.lit", arguments), vec![])
}

/// The dtype of what the last call of the first item gives.
fn last_dtype(walk: &Walk) -> Option<Dtype> {
    item(walk, 0)
        .calls()
        .last()?
        .verdict()?
        .allowance()?
        .result()?
        .dtype()
        .cloned()
}

#[test]
fn repeat_by_gives_a_list_of_the_dtype_it_follows_with_every_part_of_it() {
    // Python Polars 2.2.0: `pl.col("t_ms").repeat_by(2)` is `List(Datetime("ms"))`,
    // `pl.col("l_ms").repeat_by("a")` `List(List(Datetime("ms")))` and `pl.col("s").repeat_by(2)`
    // `List(Struct)` with the fields of `s`.
    let listed = |element: Dtype| Some(Dtype::List(Box::new(element)));
    let two = literal(json!({ "integer": 2 }), None);
    let milliseconds = repeated("t_ms", two.clone(), vec![]);
    assert_eq!(milliseconds.refusal(), None);
    assert_eq!(
        last_dtype(&milliseconds),
        listed(datetime(TimeUnit::Milliseconds))
    );
    let lists = repeated("l_ms", column_argument("a"), vec![]);
    assert_eq!(
        last_dtype(&lists),
        listed(Dtype::List(Box::new(datetime(TimeUnit::Milliseconds))))
    );
    let structs = repeated("s", two.clone(), vec![]);
    assert_eq!(
        last_dtype(&structs),
        listed(source().get("s").expect("the struct").clone())
    );
    // A method that follows the values of the column, then repeats them, keeps their time unit.
    let first = select_of(vec![col_then(
        "t_ms",
        vec![
            call("Expr.first", json!({})),
            call("Expr.repeat_by", json!({ "by": two })),
        ],
    )]);
    assert_eq!(last_dtype(&first), listed(datetime(TimeUnit::Milliseconds)));
    // A scalar repeated by a column is a list for each row, whose dtype stays the one it follows.
    let many = select_of(vec![col_then(
        "l_date",
        vec![
            call("Expr.first", json!({})),
            call("Expr.repeat_by", json!({ "by": column_argument("a") })),
        ],
    )]);
    assert_eq!(
        last_dtype(&many),
        listed(Dtype::List(Box::new(Dtype::Date)))
    );
}

#[test]
fn a_literal_without_a_dtype_stays_dynamic_in_the_list_repeat_by_gives() {
    // Python Polars 2.2.0: `pl.lit(100).repeat_by("a").list.first() + pl.col("i8")` is `Int8`, so
    // the walk does not tell what a method after the list gives.
    let walk = select_of(vec![expression_from(
        call("polars.lit", json!({ "value": { "integer": 100 } })),
        vec![
            call("Expr.repeat_by", json!({ "by": column_argument("a") })),
            call("Expr.list.first", json!({})),
        ],
    )]);
    assert_eq!(walk.refusal(), None);
    assert!(walk.not_known().is_some());
}

/// What the engine says of an integer literal as a `Time`, an `Int8` or an `Int64`, and of a null
/// as an `Int64`.
fn cast_count(value: &LiteralValue, dtype: &DocumentDtype) -> Result<Scalar, LiteralError> {
    let held = match (value, dtype.as_dtype()) {
        (LiteralValue::Null, Dtype::Int64) => ScalarValue::Null,
        (LiteralValue::Integer(integer), Dtype::Int8 | Dtype::Int64) => {
            ScalarValue::Integer(i128::from(*integer))
        }
        (LiteralValue::Integer(integer), Dtype::Time) => ScalarValue::Time(*integer),
        other => panic!("unexpected cast literal: {other:?}"),
    };
    Ok(Scalar::new(dtype.as_dtype().clone(), held).expect("a checked value"))
}

/// The walk of a select of `a` repeated by `by`, where the engine casts literals as
/// [`cast_count`] says.
fn repeated_by_a_cast(by: Value) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let engine = FixtureEngine::with_cast_literal(cast_count);
    let context = engine.context(&request);
    Document::read(
        &document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![col_then(
                "a",
                vec![call("Expr.repeat_by", json!({ "by": by }))],
            )]) }),
        )]),
        TimeZonePolicy::Validate,
    )
    .expect("a document")
    .steps()[0]
        .walk(
            0,
            &source(),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("a walk")
}

#[test]
fn a_count_of_repeats_that_no_u32_holds_is_refused_whatever_the_rows() {
    // Python Polars 2.2.0 casts the counts of `repeat_by` strictly to a `UInt32`, on an empty
    // table too, so a literal that does not cast is refused; a null gives a null list, and a float
    // is truncated toward zero.
    for by in [
        literal(json!({ "integer": -1 }), None),
        literal(json!({ "float": -1.0 }), None),
        literal(json!({ "string": "1.5" }), None),
        literal(json!({ "integer": -1 }), Some("Int8")),
        literal(json!({ "integer": 5_000_000_000_i64 }), Some("Time")),
        literal(json!({ "integer": 4_294_967_296_i64 }), Some("Int64")),
    ] {
        let walk = repeated_by_a_cast(by.clone());
        assert_eq!(refused_by(&walk), Some("range-is-valid"), "{by}");
    }
    for by in [
        literal(json!({ "integer": 0 }), None),
        literal(json!({ "float": -0.5 }), None),
        literal(json!({ "boolean": true }), None),
        literal(json!({ "boolean": null }), Some("Int64")),
        literal(json!({ "integer": 2 }), Some("Time")),
        literal(json!({ "integer": 4_294_967_295_i64 }), Some("Int64")),
    ] {
        let walk = repeated_by_a_cast(by.clone());
        assert_eq!(walk.refusal(), None, "{by}");
    }
}

#[test]
fn a_value_of_literals_is_not_looked_up_in_a_list_repeat_by_makes_of_one() {
    // Python Polars 2.2.0 panics where `pl.lit(1).is_in(pl.lit(1).repeat_by(2))` resolves its
    // schema, which `lookup-list-is-typed` refuses.
    let repeated_literal = expression_from(
        call("polars.lit", json!({ "value": { "integer": 1 } })),
        vec![call(
            "Expr.repeat_by",
            json!({ "by": literal(json!({ "integer": 2 }), None) }),
        )],
    );
    let walk = select_of(vec![expression_from(
        call("polars.lit", json!({ "value": { "integer": 1 } })),
        vec![call("Expr.is_in", json!({ "other": repeated_literal }))],
    )]);
    assert_eq!(refused_by(&walk), Some("lookup-list-is-typed"));
}

#[test]
fn a_template_is_read_where_the_call_is_built() {
    // Python Polars 2.2.0 refuses `pl.format("{}{}", "b")` for too few arguments and
    // `pl.format("{}", "b", "b")` for too many, as it builds the call; `{{}}` is one brace of the
    // string and no placeholder. A string of any number of placeholders is a `String`.
    let format = |template: &str, columns: &[&str]| {
        selecting(
            "polars.format",
            json!({
                "f_string": { "string": template },
                "args": many(columns.iter().map(|name| column_argument(name)).collect()),
            }),
        )
    };
    let allowed = format("[{}]", &["a"]);
    assert_eq!(allowed.refusal(), None);
    assert_eq!(
        after_of(&allowed),
        after(Representative::String, ResultLength::FrameLength)
    );
    assert_eq!(dtype_given(&allowed), Some(Dtype::String));
    for (template, columns) in [("{}{}", vec!["b"]), ("{}", vec!["b", "b"]), ("{}", vec![])] {
        let walk = format(template, &columns);
        assert_eq!(
            refused_by(&walk),
            Some("format-places-are-the-arguments"),
            "{template:?} of {columns:?}"
        );
    }
    let braces = format("{{}}={}", &["b"]);
    assert_eq!(braces.refusal(), None);
    // A template with no placeholder and no expression is a scalar string.
    let alone = format("{{}}", &[]);
    assert_eq!(alone.refusal(), None);
    assert_eq!(
        after_of(&alone),
        after(Representative::String, ResultLength::Scalar)
    );
}

/// The field `name` of the struct column `s`, which writes that name, then the calls `then`.
fn field_of(name: &str, then: Vec<Value>) -> Value {
    let mut methods = vec![call(
        "Expr.struct.field",
        json!({ "name": { "field": name } }),
    )];
    methods.extend(then);
    expression_from(
        call("polars.col", json!({ "name": { "columns": ["s"] } })),
        methods,
    )
}

#[test]
fn the_functions_name_their_column_as_python_does() {
    // Python Polars 2.2.0: `pl.len()` is `len`, the string of `pl.format("{}", "a")` is `a` and of
    // one with no expression `literal`, the indices of a condition are named for it, and the
    // gathering of expressions and the order of the rows for the first of them. A select that
    // writes one name twice is refused where a field read writes it, which is where the walk asks.
    let format_of = |template: &str, columns: &[&str]| {
        expression_from(
            call(
                "polars.format",
                json!({
                    "f_string": { "string": template },
                    "args": many(columns.iter().map(|name| column_argument(name)).collect()),
                }),
            ),
            vec![],
        )
    };
    let root =
        |function: &str, arguments: Value| expression_from(call(function, arguments), vec![]);
    // The indices of a condition are a count, which stands beside a scalar and not beside the
    // rows.
    let sum = || vec![call("Expr.sum", json!({}))];
    let cases: Vec<(&str, Value, &str, Vec<Value>)> = vec![
        ("len", root("polars.len", json!({})), "len", vec![]),
        (
            "the first of a format string",
            format_of("{}", &["a"]),
            "a",
            vec![],
        ),
        (
            "a format string without a placeholder",
            format_of("one", &[]),
            "literal",
            vec![],
        ),
        (
            "the condition",
            root(
                "polars.arg_where",
                json!({ "condition": column_argument("f") }),
            ),
            "f",
            sum(),
        ),
        (
            "the first of a list",
            root(
                "polars.concat_list",
                first_and_more(vec![column_argument("a"), column_argument("x")]),
            ),
            "a",
            vec![],
        ),
        (
            "the first of an array",
            root(
                "polars.concat_arr",
                first_and_more(vec![column_argument("a"), column_argument("a")]),
            ),
            "a",
            vec![],
        ),
        (
            "the first of the keys",
            root(
                "polars.arg_sort_by",
                first_and_more(vec![column_argument("a"), column_argument("x")]),
            ),
            "a",
            vec![],
        ),
    ];
    for (name, call, written, then) in cases {
        let beside = select_of(vec![call.clone(), field_of(written, then.clone())]);
        assert_eq!(
            refused_by(&beside),
            Some("written-names-are-distinct"),
            "{name} beside a field of its name"
        );
        // Another name is not the call's.
        let other = if written == "len" { "literal" } else { "len" };
        let apart = select_of(vec![call, field_of(other, then)]);
        assert_eq!(refused_by(&apart), None, "{name} beside the field {other}");
    }
}

#[test]
fn a_window_refuses_the_ranking_of_its_rows_by_a_scalar_a_method_took_of_a_scalar() {
    // Python Polars 2.2.0: `pl.arg_sort_by(a.sum().head(1)).over(b)` is refused with "expressions
    // in 'sort_by' must have matching group lengths", whatever the window joins, whatever
    // follows the call and wherever it is the key; the key `a.sum()` is one value per
    // group, which it takes.
    let sum = || call("Expr.sum", json!({}));
    let taken = || {
        col_then(
            "a",
            vec![sum(), call("Expr.head", json!({ "n": integer_literal(1) }))],
        )
    };
    let whole_group = || col_then("a", vec![sum()]);
    let windowed = |key: Value, strategy: Option<&str>, then: Vec<Value>| {
        let mut over = json!({ "partition_by": many(vec![column_argument("b")]) });
        if let Some(word) = strategy {
            over["mapping_strategy"] = json!({ "choice": word });
        }
        let mut methods = then;
        methods.push(call("Expr.over", over));
        select_of(vec![expression_from(
            call("polars.arg_sort_by", first_and_more(vec![key])),
            methods,
        )])
    };
    for strategy in [None, Some("join"), Some("explode")] {
        for then in [vec![], vec![call("Expr.abs", json!({}))], vec![sum()]] {
            let walk = windowed(taken(), strategy, then);
            assert_eq!(
                refused_by(&walk),
                Some("window-input-is-not-counted"),
                "{strategy:?}"
            );
        }
    }
    // Beside another key, and as the key of the order of another call.
    let beside = selecting(
        "polars.arg_sort_by",
        first_and_more(vec![column_argument("a"), taken()]),
    );
    assert_eq!(beside.refusal(), None);
    assert_eq!(refused_by(&windowed(whole_group(), None, vec![])), None);
    assert_eq!(
        refused_by(&windowed(whole_group(), Some("join"), vec![sum()])),
        None
    );
}

#[test]
fn a_window_refuses_the_sort_of_its_rows_by_a_scalar_a_method_took_of_a_scalar() {
    // Python Polars 2.2.0, the in-memory and the streaming engine:
    // `b.sort_by(a.first().head(1)).over(k)` is refused with "expressions in 'sort_by' must have
    // matching group lengths" under every mapping strategy, as is a taken key beside another or
    // among the keys that follow; the key `a.first()` is a scalar and `a.sum()` one value per
    // group, which the window takes.
    let taken = || {
        col_then(
            "a",
            vec![
                call("Expr.first", json!({})),
                call("Expr.head", json!({ "n": integer_literal(1) })),
            ],
        )
    };
    let windowed = |keys: Value, strategy: Option<&str>| {
        let mut over = json!({ "partition_by": many(vec![column_argument("b")]) });
        if let Some(word) = strategy {
            over["mapping_strategy"] = json!({ "choice": word });
        }
        select_of(vec![col_then(
            "x",
            vec![call("Expr.sort_by", keys), call("Expr.over", over)],
        )])
    };
    let whole_group = || col_then("a", vec![call("Expr.sum", json!({}))]);
    for strategy in [None, Some("join"), Some("explode")] {
        for keys in [
            json!({ "by": many(vec![taken()]) }),
            json!({ "by": many(vec![column_argument("a")]), "more_by": many(vec![taken()]) }),
            json!({ "by": many(vec![taken()]), "more_by": many(vec![column_argument("a")]) }),
        ] {
            let walk = windowed(keys, strategy);
            assert_eq!(
                refused_by(&walk),
                Some("window-input-is-not-counted"),
                "{strategy:?}"
            );
        }
        assert_eq!(
            refused_by(&windowed(
                json!({ "by": many(vec![whole_group()]) }),
                strategy
            )),
            None,
            "{strategy:?}"
        );
    }
    assert_eq!(
        refused_by(&windowed(
            json!({ "by": many(vec![column_argument("a")]) }),
            None
        )),
        None
    );
}
