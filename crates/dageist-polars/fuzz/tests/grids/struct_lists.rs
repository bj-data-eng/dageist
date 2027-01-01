//! The grids of this file hold to Polars what the walk says of a `List` and an `Array` of `Struct`:
//! the calls after one and the calls given one, the class and the fields that the walk gives after
//! each, and the casts of one. They check that the walk and Polars both allow or both refuse the
//! step of each cell, and, where both allow it, that the dtype that the walk gives, in full with
//! the names and the dtypes of the fields, is the one Polars resolves and gives with the rows.
//!
//! The columns are built here, apart from the world's, with several sets of fields, so that a field
//! that the walk gives is one of the column and not one of the fields that the tables measured:
//! `Struct(x: Int64, y: String)`, which the tables measured; the fields `key` and `value` of the
//! entries of a `Map`; one `Int64`; a `Date` and a `Datetime`; a `Binary`; an `Enum`; and a `List`
//! of integers. Each is a column of `Struct`, of `List` and of `Array` of two, of a value, a null
//! and a value.
//!
//! What the grids cross:
//!
//! - every method of an expression, its needed arguments filled, with the column itself as each
//!   operand and the `Struct` column of the same fields as each element, on each column of a list
//!   or an array, followed by nothing, `explode` or `implode`, in a select and in the aggregates of
//!   a group;
//! - every expression parameter of every method of an expression, given a column of lists or of
//!   arrays of the same and of other fields, its first value, and a null, after each of a few
//!   columns of other dtypes and after the columns of a list, an array and a `Struct`, in a select;
//! - each method that takes the element of a list or an array, given the first value of a column of
//!   structs of the same and of other fields, and a null, on each list and array;
//! - `LazyFrame.shift` of a table of one column of a list or an array, filled with its first value
//!   and with a null;
//! - every function that puts the values of its expressions in one dtype, given two of the columns
//!   of structs and of other dtypes, and three of them, in a select;
//! - each slice of an `Array` with `as_array` and each method of `interpolate`, whose rules read
//!   the fields, on each column of an array, in a select;
//! - a cast, strict or not, of each column of a list or an array to each dtype that a document
//!   writes and to lists of them; a strict replacement and `repeat` given each such column and
//!   dtype; in a select, in each of Polars' engines.
//!
//! What the axes leave out: the dtypes of the fields besides those above, the columns of one of the
//! other sets of fields in the grids of arguments and of functions, `arctan2`, which ends the
//! process it is asked in on a `Struct`, and the contexts besides those that a grid names. The
//! grids of each class and of each context cross every method with the columns of the world, whose
//! lists and arrays of `Struct` hold the measured fields.

use dageist_catalog::allowed::table::coerces;
use dageist_catalog::allowed::{Context, Outer, Representative};
use dageist_catalog::{Applies, Entry, Kind, Shape};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern};
use dageist_polars::polars_types::from_polars_dtype;
use dageist_polars_fuzz::axes::{self, Param};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc;
use dageist_polars_fuzz::judge::{
    Case, Connections, Depth, Kind as Cell, Outcome, Question, exact_end_dtype_difference,
    rows_dtype_difference,
};
use dageist_polars_fuzz::world::{Column, World, name_of};
use polars::prelude::{
    DataFrame, DataType, Engine, FrozenCategories, IntoSeries, ListChunked, NamedFrom, Series,
    StructChunked, TimeUnit,
};
use serde_json::{Map, Value, json};

/// The sets of fields, by the label of each.
const FIELDS: [&str; 7] = ["xy", "kv", "one", "dated", "binary", "enum", "nested"];

/// Two values of each field of the set `label`, as a struct holds them.
fn fields_of(label: &str) -> Vec<Series> {
    let series = |name: &str, values: Series| values.with_name(name.into());
    let integers = |name: &str| Series::new(name.into(), [1_i64, 3]);
    let strings = |name: &str| Series::new(name.into(), ["a", "c"]);
    match label {
        "xy" => vec![integers("x"), strings("y")],
        "kv" => vec![strings("key"), integers("value")],
        "one" => vec![integers("x")],
        "dated" => vec![
            series(
                "d",
                integers("d")
                    .cast(&DataType::Date)
                    .expect("integers as dates"),
            ),
            series(
                "t",
                integers("t")
                    .cast(&DataType::Datetime(TimeUnit::Milliseconds, None))
                    .expect("integers as datetimes"),
            ),
        ],
        "binary" => vec![
            strings("b")
                .cast(&DataType::Binary)
                .expect("strings as bytes"),
        ],
        "enum" => {
            let categories = FrozenCategories::new(["a", "c"]).expect("categories that differ");
            vec![
                strings("c")
                    .cast(&DataType::from_frozen_categories(categories))
                    .expect("strings as categories"),
            ]
        }
        _ => vec![series(
            "l",
            ListChunked::from_iter([
                Some(Series::new("".into(), [1_i64])),
                Some(Series::new("".into(), [3_i64])),
            ])
            .into_series(),
        )],
    }
}

/// The form of a column of the set `label`: `Struct`, `List` or `Array`.
const FORMS: [&str; 3] = ["Struct", "List", "Array"];

/// The column of the form `form` of the set `label`: the first value, a null and the second, where
/// a list holds both values in its first row and the second in its third, and an array the two in
/// its first row and the two the other way around in its third.
fn made(form: &str, label: &str) -> (Column, Series) {
    let name = format!("{form} of {label}");
    let fields = fields_of(label);
    let structs = StructChunked::from_series("".into(), 2, fields.iter())
        .expect("fields of one height make a struct")
        .into_series();
    let both = structs.clone();
    let mut reversed = structs.slice((1_usize, 1));
    reversed
        .append(&structs.slice((0_usize, 1)))
        .expect("values of one dtype");
    let column = match form {
        "Struct" => {
            let mut rows = structs.slice((0_usize, 1));
            rows.append(&Series::full_null("".into(), 1, structs.dtype()))
                .expect("a null of the dtype");
            rows.append(&structs.slice((1_usize, 1)))
                .expect("values of one dtype");
            rows
        }
        "List" => ListChunked::from_iter([Some(both), None, Some(structs.slice((1_usize, 1)))])
            .into_series(),
        _ => {
            let width = DataType::Array(Box::new(structs.dtype().clone()), 2);
            ListChunked::from_iter([Some(both), None, Some(reversed)])
                .into_series()
                .cast(&width)
                .expect("lists of two cast to an array of two")
        }
    };
    let column = column.with_name(name_of(&name).into());
    let held = Column {
        class: Representative::of(&from_polars_dtype(column.dtype())),
        label: name,
        name: column.name().to_string(),
        dtype: column.dtype().clone(),
    };
    (held, column)
}

/// The table of the helper columns and each column of structs.
fn table() -> DataFrame {
    static TABLE: std::sync::LazyLock<DataFrame> = std::sync::LazyLock::new(|| {
        let mut frame = World::get().of(&[]);
        for form in FORMS {
            for label in FIELDS {
                let (_, values) = made(form, label);
                frame.with_column(values.into()).expect("three rows");
            }
        }
        frame
    });
    TABLE.clone()
}

/// The columns of the forms `forms` and the sets of fields `sets`, as an axis.
fn columns(name: &'static str, forms: &[&str], sets: &[&str]) -> Choices<Column> {
    let mut axis = Choices::new(name);
    for form in forms {
        for label in sets {
            let (column, _) = made(form, label);
            axis = axis.with(column.label.clone(), column);
        }
    }
    axis
}

/// Every refusal answers, the rows are executed, and the classes are held to Polars. A step that
/// the walk cannot tell for what it does not know is not taken to allow it.
fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Execution)
        .with_dtypes()
        .cannot_tell(|words| words.contains("not known"))
}

/// The outcome of the case `built` builds, as `question` answers it, with the full dtype of its
/// last call held to Polars', and the dtypes of the rows held to those of the schema.
fn judged(question: Question, built: impl Fn() -> Result<Case, String>) -> Judged<Outcome> {
    let judged = question.judge(built());
    if !matches!(judged.outcome(), Outcome::BothAllow) {
        return judged;
    }
    let Ok(case) = built() else { return judged };
    exact_end_dtype_difference(&case)
        .or_else(|| rows_dtype_difference(&case, question.engine))
        .map_or(judged, |words| {
            Judged::new(Outcome::DtypeDiffers(words)).decided_by("the dtypes")
        })
}

fn case(context: Context, expression: Result<Value, String>) -> Result<Case, String> {
    contexts::at_with(context, expression?, table(), World::get().other().clone())
}

/// The contexts of the grid of every method.
fn places() -> Choices<Context> {
    Choices::of(
        "context",
        [
            ("select", Context::step(Outer::Select)),
            ("agg", Context::step(Outer::Aggregate)),
        ],
    )
}

/// The set of fields of the column `column`, as its label says it.
fn set_of(column: &Column) -> &str {
    column.label.rsplit(' ').next().unwrap_or_default()
}

/// The arguments a method is given after `column`: each needed parameter that is an operand given
/// the column itself, an element given the `Struct` column of the same fields, a `by` the helper
/// integers, a count of 1, `reshape` one dimension of every value, a `dtype` `String`, each other
/// one what [`axes::filler`] gives it, and `over` a partition of the helper integers.
fn needed_arguments(entry: &'static Entry, column: &Column) -> Result<Value, String> {
    let mut arguments = Map::new();
    for parameter in entry.parameters() {
        if !parameter.is_needed() {
            continue;
        }
        let expression = matches!(parameter.kind(), Kind::Expression(_));
        let many = |value: Value| match parameter.shape() {
            Shape::Many => doc::many(vec![value]),
            Shape::One | Shape::PerItem(_) => value,
        };
        let value = match parameter.name() {
            "by" | "more_by" => many(doc::column("n")),
            "n" if expression => doc::integer_literal(1),
            "dimensions" => doc::many(vec![doc::integer(-1)]),
            "other" | "value" | "new" | "old" | "default" if expression => {
                many(doc::column(&column.name))
            }
            "element" | "item" if expression => many(doc::column(&name_of(&format!(
                "Struct of {}",
                set_of(column)
            )))),
            _ if parameter.kind() == Kind::Dtype => doc::dtype("String"),
            _ => axes::filler(entry, parameter, Some(column))?,
        };
        arguments.insert(parameter.name().to_owned(), value);
    }
    if entry.id().as_str() == "Expr.over" {
        arguments.insert("partition_by".to_owned(), doc::many(vec![doc::column("n")]));
    }
    Ok(Value::Object(arguments))
}

/// What follows the method: nothing, or a call that takes the elements out or gathers the values.
fn followed() -> Choices<Option<&'static str>> {
    Choices::of(
        "followed by",
        [
            ("nothing", None),
            ("explode", Some("Expr.explode")),
            ("implode", Some("Expr.implode")),
        ],
    )
}

#[derive(Default)]
struct Methods {
    column: Option<Column>,
    method: Option<&'static Entry>,
    followed: Option<Option<&'static str>>,
    context: Option<Context>,
}

#[test]
fn each_method_after_a_list_or_an_array_of_structs_gives_the_fields_polars_gives() {
    let methods = axes::entries("method", Applies::Expression).keep_unless(|_, entry| {
        needed_arguments(entry, &made("List", "xy").0)
            .err()
            .map(|why| format!("a needed argument of it is one no grid gives: {why}"))
    });
    Grid::new("struct-lists-methods")
        .axis(
            columns("column", &["List", "Array"], &FIELDS),
            |point: &mut Methods, column| point.column = Some(column.clone()),
        )
        .axis(methods, |point, entry| point.method = Some(*entry))
        .axis(followed(), |point, after| point.followed = Some(*after))
        .axis(places(), |point, context| point.context = Some(*context))
        .judge(|point| {
            let column = point.column.as_ref().expect("a column");
            let entry = point.method.expect("a method");
            judged(question(), || {
                let arguments = needed_arguments(entry, column)?;
                let mut calls = vec![doc::call(entry.id().as_str(), arguments)];
                if let Some(after) = point.followed.expect("what follows") {
                    calls.push(doc::call(after, json!({})));
                }
                case(
                    point.context.expect("a context"),
                    Ok(doc::column_then(&column.name, calls)),
                )
            })
        })
        .assert_agree(&known_methods(), 1);
}

fn known_methods() -> Vec<Known<Cell>> {
    let walk = |pattern: Pattern, reason, words| {
        Known::new(Cell::WalkRefusesOnly, pattern, reason).saying(words)
    };
    let method = |label: &'static str| Pattern::new().is("method", label);
    let not_told = |pattern: Pattern, reason, words| {
        Known::new(Cell::CannotTellPolarsAllows, pattern, reason).saying(words)
    };
    vec![
        not_told(
            method("Expr.gather"),
            "the index is a numeric literal without an explicit dtype, which the walk leaves not \
             known, so it does not say what `gather` gives of it (#227)",
            "the dtype of an argument of `Expr.gather` is not known",
        ),
        not_told(
            Pattern::new()
                .one_of(
                    "method",
                    [
                        "Expr.implode",
                        "Expr.list.concat",
                        "Expr.repeat_by",
                        "Expr.rolling",
                    ],
                )
                .one_of("followed by", ["explode", "implode"]),
            "the method gathers a list or an array of structs into a list of lists or of arrays, \
             which has no class, so the walk cannot tell what follows it (#237)",
            "the dtype of the expression before",
        ),
        walk(
            method("Expr.interpolate").one_of("column", ["Array of dated", "Array of enum"]),
            "Polars gives the stored values of a field under the dtype of its schema where it \
             interpolates an `Array`, which the rule refuses whatever follows it (#846)",
            "rule array-interpolate-keeps-its-dtype",
        ),
        walk(
            method("Expr.reverse").starts("column", "Array of"),
            "Polars panics where it reverses an `Array` that holds no integer and no float in the \
             in-memory engine, and in the streaming engine with 1 or 2 threads; with 3 or more the \
             streaming engine reverses it, which the rule refuses (#292)",
            "rule element-dtype-is-implemented",
        )
        .shared(),
        walk(
            method("Expr.is_in"),
            "the column itself is a collection nested as deeply as the value it follows, which \
             Polars deprecates and the rule refuses (#237)",
            "rule is-in-takes-a-list",
        ),
        walk(
            method("Expr.fill_nan"),
            "the value is the followed column itself, which Polars takes and fills nothing with; \
             the tables measured the value as another column, which Polars refuses as it runs the \
             rows (#895)",
            "`is_not_nan` operation not supported",
        ),
        walk(
            method("Expr.list.diff")
                .one_of("column", ["List of dated", "List of nested", "List of one"]),
            "the tables measured a `String` field, whose difference Polars refuses; it takes the \
             difference of these fields (#895)",
            "sub operation not supported",
        ),
        walk(
            Pattern::new().one_of(
                "method",
                [
                    "Expr.arr.mean",
                    "Expr.arr.median",
                    "Expr.arr.std",
                    "Expr.arr.var",
                    "Expr.list.std",
                    "Expr.list.var",
                ],
            ),
            "Polars plans the `Struct` and gives null `Float64` values, a dtype other than planned",
            "the rows give Float",
        ),
        walk(
            method("Expr.replace_strict").starts("column", "Array of"),
            "the column is replaced with itself, which the tables measured by each parameter \
             apart, beside a `Struct`, and refused (#890)",
            "failed to determine supertype",
        ),
        Known::new(
            Cell::PolarsRefusesOnly,
            Pattern::new().one_of("method", ["Expr.item", "Expr.list.item"]),
            "`item` takes one value, and the column or its sub-lists hold another number, which \
             the data decide",
        )
        .saying("expected a single value"),
        Known::new(
            Cell::PolarsRefusesOnly,
            method("Expr.list.to_array"),
            "the lists of the column hold one value or two, which Polars refuses as an `Array` of \
             one, as the data decide",
        )
        .saying("not all elements have the specified width"),
        Known::new(
            Cell::DtypeDiffers,
            Pattern::new()
                .one_of(
                    "method",
                    [
                        "Expr.arg_max",
                        "Expr.arg_min",
                        "Expr.count",
                        "Expr.has_nulls",
                        "Expr.is_empty",
                        "Expr.is_sorted",
                        "Expr.len",
                        "Expr.n_unique",
                        "Expr.null_count",
                    ],
                )
                .is("followed by", "explode")
                .is("context", "agg"),
            "`explode` of a scalar of a column that is no list can give a list for each group, \
             and the walk keeps the dtype of the value (#244)",
        ),
    ]
}

/// The expression parameters that a list or an array of structs can be given for.
fn parameters(name: &'static str) -> Choices<Param> {
    axes::expression_parameters(name)
}

/// The columns that a method given a list, an array or a `Struct` of structs follows: columns of a
/// few other dtypes of the world, and the columns of structs of three sets of fields.
fn receivers() -> Choices<Column> {
    let mut axis = Choices::new("receiver");
    for label in [
        "Int64",
        "Float64",
        "String",
        "Boolean",
        "Date",
        "Null",
        "List(Int64)",
        "List(String)",
        "Array(Int64, 2)",
    ] {
        let column = World::get().column(label).clone();
        axis = axis.with(label, column);
    }
    for form in FORMS {
        for set in ["xy", "one", "dated"] {
            let (column, _) = made(form, set);
            axis = axis.with(column.label.clone(), column);
        }
    }
    axis
}

/// The table of the world columns that these grids follow as well as the structs.
fn table_of_receivers() -> DataFrame {
    static TABLE: std::sync::LazyLock<DataFrame> = std::sync::LazyLock::new(|| {
        let mut frame = table();
        for label in [
            "Int64",
            "Float64",
            "String",
            "Boolean",
            "Date",
            "Null",
            "List(Int64)",
            "List(String)",
            "Array(Int64, 2)",
        ] {
            let column = World::get().column(label);
            let values = World::get()
                .frame()
                .column(&column.name)
                .expect("a column of the world")
                .clone();
            frame.with_column(values).expect("three rows");
        }
        frame
    });
    TABLE.clone()
}

/// The values that a parameter is given: each column of lists and arrays of structs, its first
/// value, which is a scalar of its dtype, and a null. The grid of the elements gives the `Struct`
/// values, which the grids of the classes cross.
fn givens() -> Choices<Value> {
    let mut axis = Choices::new("given");
    for form in ["List", "Array"] {
        for set in ["xy", "one", "dated"] {
            let (column, _) = made(form, set);
            axis = axis
                .with(column.label.clone(), doc::column(&column.name))
                .with(
                    format!("the first of {}", column.label),
                    doc::column_then(&column.name, vec![doc::call("Expr.first", json!({}))]),
                );
        }
    }
    axis.with("a null", null())
}

#[derive(Default)]
struct Arguments {
    receiver: Option<Column>,
    parameter: Option<Param>,
    argument: Option<Value>,
}

#[test]
fn each_method_given_a_list_or_an_array_of_structs_is_what_polars_says() {
    Grid::new("struct-lists-arguments")
        .axis(receivers(), |point: &mut Arguments, column| {
            point.receiver = Some(column.clone());
        })
        .axis(parameters("parameter"), |point, parameter| {
            point.parameter = Some(*parameter);
        })
        .axis(givens(), |point, value| {
            point.argument = Some(value.clone());
        })
        .judge(|point| {
            let receiver = point.receiver.as_ref().expect("a receiver");
            let parameter = point.parameter.as_ref().expect("a parameter");
            let argument = point.argument.as_ref().expect("an argument");
            judged(question(), || {
                let arguments = axes::arguments(parameter, argument, receiver)?;
                let expression = doc::column_then(
                    &receiver.name,
                    vec![doc::call(parameter.method(), arguments)],
                );
                contexts::at_with(
                    Context::step(Outer::Select),
                    expression,
                    table_of_receivers(),
                    World::get().other().clone(),
                )
            })
        })
        .assert_agree(&known_arguments(), 1);
}

fn known_arguments() -> Vec<Known<Cell>> {
    let walk = |pattern: Pattern, reason, words| {
        Known::new(Cell::WalkRefusesOnly, pattern, reason).saying(words)
    };
    let not_told = |pattern: Pattern, reason, words| {
        Known::new(Cell::CannotTellPolarsAllows, pattern, reason).saying(words)
    };
    let parameter = |label: &'static str| Pattern::new().is("parameter", label);
    let a_null = || Pattern::new().is("given", "a null");
    vec![
        not_told(
            a_null(),
            "the walk does not have the dtype of a null literal without an explicit dtype as the \
             call reads it (#228)",
            "the dtype of an argument of",
        ),
        not_told(
            Pattern::new(),
            "the walk does not tell arithmetic on a struct, which Polars does field by field: a \
             limit the walk has by design",
            "arithmetic on a `Struct`",
        ),
        not_told(
            a_null(),
            "a null given as a count or a share after a list or an array of structs: the tables \
             measured the method on a list of numbers, with a number cast to `Null`, so the walk \
             does not judge it (#228)",
            "the dtype the arguments decide",
        ),
        walk(
            a_null().is("parameter", "Expr.sub(other)"),
            "Polars gives a `Duration` where it subtracts a `Date` or a `Datetime` field from a \
             null, another dtype than it plans, which this judge, comparing what each accepts, does \
             not see",
            "struct-arithmetic-needs-numbers",
        ),
        walk(
            parameter("Expr.shift(fill_value)"),
            "the fill has no supertype with what is shifted, where one of the two is a list or an \
             array of structs: Polars panics in the streaming engine, which the tables measure, and \
             the in-memory engine answers (#889)",
            "should not fail: SchemaMismatch",
        ),
        walk(
            Pattern::new().is("given", "a null").one_of(
                "parameter",
                ["Expr.replace(old)", "Expr.replace_strict(old)"],
            ),
            "the tables measured `old` as a column, whose nulls Polars refuses as duplicates; one \
             null literal is no duplicate (#228)",
            "must not contain duplicates",
        ),
        walk(
            parameter("Expr.replace(old)"),
            "the tables measured `old` as a column of lists, which Polars refuses; the first value \
             of such a column is one list, whose values Polars replaces (#890)",
            "must be a scalar value",
        ),
        walk(
            a_null(),
            "the tables measured the order comparison beside a null column, which Polars refuses for \
             a list, an array or a struct; it takes a null literal (#228)",
            "comparison between series of dtype",
        ),
        walk(
            a_null(),
            "Polars gives the rows another dtype than it plans beside a null literal, which this \
             judge, comparing what each accepts, does not see",
            "the schema says",
        ),
        walk(
            parameter("Expr.extend_constant(value)"),
            "the count is 0, so Polars extends by no value and casts none, where the tables record \
             that it refuses the cast of one",
            "is incompatible with expected type",
        ),
        walk(
            a_null().one_of(
                "receiver",
                [
                    "Int64",
                    "Float64",
                    "String",
                    "Boolean",
                    "Date",
                    "Null",
                    "List(Int64)",
                    "Array(Int64, 2)",
                    "List(String)",
                    "Struct of xy",
                    "Struct of one",
                    "Struct of dated",
                ],
            ),
            "the tables measure a null given as a count, a share or an element by a number cast to \
             `Null`, which no number casts to; Polars takes a null (#228)",
            "to `null` failed",
        ),
        Known::new(
            Cell::PolarsRefusesOnly,
            a_null().one_of(
                "parameter",
                ["Expr.hist(bins)", "Expr.str.replace_all(value)"],
            ),
            "Polars refuses a null literal here, which the tables do not ask it (#228)",
        )
        .saying_one_of(&["nulls not supported", "cannot be 'null'"]),
        Known::new(
            Cell::CannotTellPolarsAllows,
            Pattern::new().one_of(
                "parameter",
                [
                    "Expr.dt.replace(hour)",
                    "Expr.dt.replace(microsecond)",
                    "Expr.dt.replace(minute)",
                    "Expr.dt.replace(second)",
                    "Expr.over(more_exprs)",
                    "Expr.over(order_by)",
                    "Expr.over(partition_by)",
                    "Expr.replace_strict(old)",
                    "Expr.sort_by(by)",
                    "Expr.sort_by(more_by)",
                ],
            ),
            "another argument of the call is a literal without an explicit dtype, whose dtype the \
             walk does not have as the call reads it (#227)",
        )
        .saying("the dtype of an argument of"),
        Known::new(
            Cell::CannotTellPolarsAllows,
            Pattern::new(),
            "the walk does not judge two values whose `Struct`s have other fields (#893 for a \
             comparison, #894 for a supertype); a run refuses the calls that put them in one dtype",
        )
        .saying("`Struct`s with different fields"),
        walk(
            parameter("Expr.is_in(other)"),
            "the column itself is a collection nested as deeply as the value it follows, which \
             Polars deprecates and the rule refuses (#237)",
            "rule is-in-takes-a-list",
        ),
        walk(
            parameter("Expr.fill_nan(value)"),
            "the value is a column of the same dtype, which Polars takes and fills nothing with; \
             the tables measured the value as another column, which Polars refuses as it runs \
             the rows (#895)",
            "`is_not_nan` operation not supported",
        ),
        walk(
            Pattern::new().contains_one_of("given", ["List of one", "Array of one"]),
            "Polars casts a number to a `Struct` of one field, which the tables, measured on a \
             `Struct` of two fields, refuse (#895)",
            "must specify one field in the struct",
        ),
        Known::new(
            Cell::WalkRefusesOnly,
            parameter("Expr.replace_strict(old)"),
            "the tables measured `old` apart from `new`, beside values of the measured dtypes, \
             and refused what Polars takes beside the literal `new` of this cell (#890)",
        )
        .saying_one_of(&[
            "failed to determine supertype",
            "conversion from `struct",
            "`new` must be a scalar value",
            "'new' must be a scalar value",
            "'old' must be a scalar value",
        ]),
    ]
}

/// The functions that put the values of their expressions in one dtype.
fn functions() -> Choices<&'static Entry> {
    axes::entries("function", Applies::Function).keep_unless(|_, entry| match entry.id().as_str() {
        "polars.arctan2" => Some(
            "Polars overflows its stack on a `Struct` given as the `y`, which ends the \
                 process (#710): `struct_angle.rs` asks it in a child process"
                .to_owned(),
        ),
        id => (!coerces(id))
            .then(|| "it puts the values of no two expressions in one dtype".to_owned()),
    })
}

/// A null literal.
fn null() -> Value {
    doc::expression_from(
        doc::call("polars.lit", json!({ "value": { "boolean": null } })),
        Vec::new(),
    )
}

/// The values a function is given: a column of structs, or a value of another dtype.
fn values() -> Vec<(&'static str, Value)> {
    let held = |form: &str, set: &str| doc::column(&name_of(&format!("{form} of {set}")));
    vec![
        ("List of xy", held("List", "xy")),
        ("List of one", held("List", "one")),
        ("List of dated", held("List", "dated")),
        ("Struct of xy", held("Struct", "xy")),
        ("Struct of one", held("Struct", "one")),
        ("Array of xy", held("Array", "xy")),
        ("String", doc::column("c_String")),
        ("Binary", doc::column("c_Binary")),
        ("Int64", doc::column("c_Int64")),
        ("a number", doc::integer_literal(1)),
        ("a null", null()),
    ]
}

/// The arguments of the function `entry` given `values`, each in its first expression parameter
/// and the rest after it.
fn given_to(entry: &'static Entry, values: &[Value]) -> Result<Value, String> {
    let expressions: Vec<_> = entry
        .parameters()
        .iter()
        .filter(|parameter| matches!(parameter.kind(), Kind::Expression(_)))
        .collect();
    let mut arguments = Map::new();
    let (first, rest) = values.split_first().ok_or("a function of no value")?;
    match expressions.as_slice() {
        [only] => {
            arguments.insert(only.name().to_owned(), doc::many(values.to_vec()));
        }
        [head, tail, ..] if head.shape() == Shape::One && rest.len() == 1 => {
            arguments.insert(head.name().to_owned(), first.clone());
            let given = match tail.shape() {
                Shape::Many => doc::many(rest.to_vec()),
                Shape::One | Shape::PerItem(_) => rest[0].clone(),
            };
            arguments.insert(tail.name().to_owned(), given);
        }
        [head, tail, ..] if head.shape() == Shape::One && tail.shape() == Shape::Many => {
            arguments.insert(head.name().to_owned(), first.clone());
            arguments.insert(tail.name().to_owned(), doc::many(rest.to_vec()));
        }
        _ => return Err("it takes no such number of values".to_owned()),
    }
    for parameter in entry.parameters() {
        if parameter.is_needed() && !arguments.contains_key(parameter.name()) {
            arguments.insert(
                parameter.name().to_owned(),
                axes::filler(entry, parameter, None)?,
            );
        }
    }
    Ok(Value::Object(arguments))
}

/// Whether the label of a value names a list or an array of structs.
fn is_of_structs(label: &str) -> bool {
    label.starts_with("List of") || label.starts_with("Array of")
}

/// The pairs of values a function is given, one of them a list or an array of structs: the grids of
/// the classes cross the `Struct` columns.
fn pairs() -> Choices<Vec<Value>> {
    let values = values();
    let mut axis = Choices::new("values");
    for (first_label, first) in &values {
        for (second_label, second) in &values {
            if !is_of_structs(first_label) && !is_of_structs(second_label) {
                continue;
            }
            axis = axis.with(
                format!("{first_label} and {second_label}"),
                vec![first.clone(), second.clone()],
            );
        }
    }
    axis
}

/// Three values of which the first is a list of structs, and the last a `Binary` or a null.
fn triples() -> Choices<Vec<Value>> {
    let values = values();
    let mut axis = Choices::new("values");
    for (first_label, first) in &values {
        if !first_label.starts_with("List of") {
            continue;
        }
        for (second_label, second) in &values {
            for (third_label, third) in &values {
                if !matches!(*third_label, "Binary" | "a null") {
                    continue;
                }
                axis = axis.with(
                    format!("{first_label}, {second_label} and {third_label}"),
                    vec![first.clone(), second.clone(), third.clone()],
                );
            }
        }
    }
    axis
}

/// The functions that put the values of any number of expressions in one dtype.
fn functions_of_many() -> Choices<&'static Entry> {
    functions().keep_unless(|_, entry| {
        matches!(
            entry.id().as_str(),
            "polars.corr" | "polars.cov" | "polars.rolling_corr" | "polars.rolling_cov"
        )
        .then(|| "it takes two values".to_owned())
    })
}

#[derive(Default)]
struct Gathered {
    function: Option<&'static Entry>,
    values: Vec<Value>,
}

/// The grid of `functions` given each of `values`.
fn gathered(
    name: &'static str,
    functions: Choices<&'static Entry>,
    values: Choices<Vec<Value>>,
) -> Grid<Gathered> {
    Grid::new(name)
        .axis(functions, |point: &mut Gathered, entry| {
            point.function = Some(*entry);
        })
        .axis(values, |point, values| point.values.clone_from(values))
}

/// The outcome of the step that selects the function of `point` given its values.
fn judged_function(point: &Gathered) -> Judged<Outcome> {
    let entry = point.function.expect("a function");
    judged(question(), || {
        let arguments = given_to(entry, &point.values)?;
        let expression =
            doc::expression_from(doc::call(entry.id().as_str(), arguments), Vec::new());
        contexts::at_with(
            Context::step(Outer::Select),
            expression,
            table_of_binary(),
            World::get().other().clone(),
        )
    })
}

#[test]
fn a_function_of_two_values_with_a_list_or_an_array_of_structs_is_what_polars_says() {
    gathered("struct-lists-functions", functions(), pairs())
        .judge(judged_function)
        .assert_agree(&known_functions(), 1);
}

#[test]
fn a_function_of_three_values_with_a_list_of_structs_is_what_polars_says() {
    gathered(
        "struct-lists-functions-of-three",
        functions_of_many(),
        triples(),
    )
    .judge(judged_function)
    .assert_agree(&known_functions_of_three(), 1);
}

/// The table of the columns of structs, and a column each of `String`, `Binary` and `Int64`.
fn table_of_binary() -> DataFrame {
    static TABLE: std::sync::LazyLock<DataFrame> = std::sync::LazyLock::new(|| {
        let mut frame = table();
        for label in ["String", "Binary", "Int64"] {
            let column = World::get().column(label);
            let values = World::get()
                .frame()
                .column(&column.name)
                .expect("a column of the world")
                .clone();
            frame.with_column(values).expect("three rows");
        }
        frame
    });
    TABLE.clone()
}

/// Why the walk does not tell a function of a list or an array of structs whose fields differ.
const OTHER_FIELDS: &str = "the walk does not judge two values whose `Struct`s have other fields \
     (#894); a run refuses the calls that put them in one dtype";

fn known_functions() -> Vec<Known<Cell>> {
    vec![
        Known::new(
            Cell::CannotTellPolarsAllows,
            Pattern::new().is("function", "polars.concat_list").one_of(
                "values",
                ["List of one and a number", "a number and List of one"],
            ),
            "the number is a literal without an explicit dtype, whose dtype the walk does not have \
             (#227); Polars plans a list of the field's dtype and gives a list of the `Struct`, \
             and a run refuses it (#891)",
        )
        .saying("the dtype of an argument of"),
        Known::new(Cell::CannotTellPolarsAllows, Pattern::new(), OTHER_FIELDS)
            .saying("`Struct`s with different fields"),
        Known::new(
            Cell::WalkRefusesOnly,
            Pattern::new()
                .is("function", "polars.concat_list")
                .one_of("values", ["Int64 and List of one", "List of one and Int64"]),
            "Polars casts a number of a column to a `Struct` of one field, which the tables, \
             measured on a `Struct` of two fields, refuse (#895)",
        )
        .saying("must specify one field in the struct"),
    ]
}

fn known_functions_of_three() -> Vec<Known<Cell>> {
    vec![
        Known::new(
            Cell::CannotTellPolarsAllows,
            Pattern::new().is("values", "List of one, a number and a null"),
            "the number is a literal without an explicit dtype, whose dtype the walk does not have \
             (#227)",
        )
        .saying("the dtype of an argument of"),
        Known::new(
            Cell::CannotTellPolarsAllows,
            Pattern::new(),
            "the walk does not say the supertype of three or more expressions of different \
             dtypes, which the tables measure two at a time (#384)",
        )
        .saying("the supertype of three or more expressions"),
        Known::new(
            Cell::PolarsPanicked,
            Pattern::new().is("function", "polars.concat_list").one_of(
                "values",
                [
                    "List of one, String and Binary",
                    "List of xy, String and Binary",
                ],
            ),
            "Polars panics where it joins a `List` of `Struct`, a `String` and a `Binary`, which \
             the walk cannot tell and a run refuses (#891)",
        )
        .saying("assertion `left == right` failed"),
    ]
}

/// The dtypes a value is cast to: each that a document writes with no parameter, and lists of a
/// few of them.
fn targets() -> Choices<&'static str> {
    let words = [
        "Int8",
        "Int64",
        "UInt64",
        "Float64",
        "String",
        "Binary",
        "Boolean",
        "Date",
        "Time",
        "Datetime(time_unit='us', time_zone=None)",
        "Duration(time_unit='us')",
        "Categorical",
        "Enum(categories=['a', 'c'])",
        "Null",
        "List(Int64)",
        "List(Float64)",
        "List(String)",
        "List(Binary)",
        "List(Boolean)",
        "List(Date)",
        "List(Categorical)",
        "List(Null)",
        "List(List(String))",
        "List(List(Int64))",
    ];
    Choices::of("to", words.map(|word| (word, word)))
}

/// The calls that cast a value to a dtype they are given.
const CASTS: [&str; 5] = [
    "cast",
    "cast, not strict",
    "new of replace_strict",
    "default of replace_strict",
    "value of repeat",
];

/// The expression in which `call` casts the column `column` to `word`.
fn cast_of(call: &str, column: &str, word: &str) -> Value {
    let dtype = doc::dtype(word);
    match call {
        "cast" => doc::column_then(
            column,
            vec![doc::call("Expr.cast", json!({ "dtype": dtype }))],
        ),
        "cast, not strict" => doc::column_then(
            column,
            vec![doc::call(
                "Expr.cast",
                json!({ "dtype": dtype, "strict": doc::boolean(false) }),
            )],
        ),
        "value of repeat" => doc::expression_from(
            doc::call(
                "polars.repeat",
                json!({
                    "value": doc::column_then(column, vec![doc::call("Expr.first", json!({}))]),
                    "n": doc::integer_literal(3),
                    "dtype": dtype,
                }),
            ),
            Vec::new(),
        ),
        given => {
            let mut arguments = json!({
                "old": doc::integer_literal(1),
                "new": doc::integer_literal(1),
                "return_dtype": dtype,
            });
            let parameter = if given == "new of replace_strict" {
                "new"
            } else {
                "default"
            };
            arguments[parameter] =
                doc::column_then(column, vec![doc::call("Expr.first", json!({}))]);
            doc::column_then("n", vec![doc::call("Expr.replace_strict", arguments)])
        }
    }
}

#[derive(Default)]
struct Casts {
    column: Option<Column>,
    call: Option<&'static str>,
    word: Option<&'static str>,
    engine: Option<Engine>,
}

#[test]
fn a_cast_of_a_list_or_an_array_of_structs_is_what_polars_says() {
    Grid::new("struct-lists-casts")
        .axis(
            columns("column", &["List", "Array"], &["xy", "one", "dated"]),
            |point: &mut Casts, column| point.column = Some(column.clone()),
        )
        .axis(
            Choices::of("call", CASTS.map(|call| (call, call))),
            |point, call| point.call = Some(*call),
        )
        .axis(targets(), |point, word| point.word = Some(*word))
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine)
        })
        .judge(|point| {
            let column = point.column.as_ref().expect("a column");
            let engine = point.engine.expect("an engine");
            let built = || {
                case(
                    Context::step(Outer::Select),
                    Ok(cast_of(
                        point.call.expect("a call"),
                        &column.name,
                        point.word.expect("a dtype"),
                    )),
                )
            };
            let judged = judged(question().on(engine), built);
            // The rule refuses a cast that Polars takes and gives another dtype than it plans.
            match (judged.outcome(), built()) {
                (Outcome::WalkRefusesOnly { walk }, Ok(case))
                    if walk.contains("nested-struct-casts-to-strings")
                        && rows_dtype_difference(&case, Engine::InMemory).is_some() =>
                {
                    Judged::new(Outcome::BothRefuse)
                        .decided_by("Polars gives another dtype than it plans")
                }
                _ => judged,
            }
        })
        .assert_agree(&known_casts(), 1);
}

fn known_casts() -> Vec<Known<Cell>> {
    let _ = Pattern::new();
    Vec::new()
}

/// The calls on an `Array` whose rules read the dtypes of the fields of its `Struct`.
fn cuts() -> Choices<(&'static str, Value)> {
    let calls = [
        (
            "head",
            "Expr.arr.head",
            json!({ "as_array": doc::boolean(true) }),
        ),
        (
            "tail",
            "Expr.arr.tail",
            json!({ "as_array": doc::boolean(true) }),
        ),
        (
            "slice",
            "Expr.arr.slice",
            json!({ "offset": doc::integer_literal(0), "as_array": doc::boolean(true) }),
        ),
        ("interpolate", "Expr.interpolate", json!({})),
        (
            "interpolate nearest",
            "Expr.interpolate",
            json!({ "method": doc::choice("nearest") }),
        ),
    ];
    Choices::of(
        "call",
        calls.map(|(label, entry, arguments)| (label, (entry, arguments))),
    )
}

#[derive(Default)]
struct Cut {
    column: Option<Column>,
    call: Option<(&'static str, Value)>,
}

#[test]
fn a_slice_or_an_interpolation_of_an_array_of_structs_is_what_polars_says() {
    Grid::new("struct-lists-array-cuts")
        .axis(
            columns("column", &["Array"], &FIELDS),
            |point: &mut Cut, column| point.column = Some(column.clone()),
        )
        .axis(cuts(), |point, call| point.call = Some(call.clone()))
        .judge(|point| {
            let column = point.column.as_ref().expect("a column");
            let (entry, arguments) = point.call.as_ref().expect("a call");
            judged(question(), || {
                case(
                    Context::step(Outer::Select),
                    Ok(doc::column_then(
                        &column.name,
                        vec![doc::call(entry, arguments.clone())],
                    )),
                )
            })
        })
        .assert_agree(&known_cuts(), 1);
}

fn known_cuts() -> Vec<Known<Cell>> {
    vec![
        Known::new(
            Cell::PolarsPanicked,
            Pattern::new().one_of("call", ["head", "slice", "tail"]),
            "Polars panics where a slice that keeps the `Array` reads a null row, as it does of \
             an `Array` of any other dtype (#742)",
        )
        .saying("FixedSizeListArray"),
        Known::new(
            Cell::PolarsPanicked,
            Pattern::new().is("call", "interpolate nearest"),
            "`nearest` has no implementation for an `Array`, and Polars panics where it calls the \
             kernel, whatever the inner dtype (#292)",
        )
        .saying("not implemented for Array"),
    ]
}

#[derive(Default)]
struct Shifted {
    column: Option<Column>,
    fill: Option<bool>,
}

#[test]
fn a_shift_of_a_table_filled_with_a_value_of_its_column_is_what_polars_says() {
    Grid::new("struct-lists-frame-shift")
        .axis(
            columns("column", &["List", "Array"], &FIELDS),
            |point: &mut Shifted, column| point.column = Some(column.clone()),
        )
        .axis(
            Choices::of("fill", [("its first value", true), ("a null", false)]),
            |point, of_the_column| point.fill = Some(*of_the_column),
        )
        .judge(|point| {
            let column = point.column.as_ref().expect("a column");
            let of_the_column = point.fill.expect("a fill");
            judged(question(), || {
                let fill = if of_the_column {
                    doc::column_then(&column.name, vec![doc::call("Expr.first", json!({}))])
                } else {
                    null()
                };
                Case::of_step(
                    "LazyFrame.shift",
                    json!({ "fill_value": fill }),
                    table()
                        .select([column.name.as_str()])
                        .map_err(|error| error.to_string())?,
                    Connections::new(),
                )
            })
        })
        .assert_agree(&[], 1);
}

/// The methods that take an element of a list or an array.
const OF_AN_ELEMENT: [&str; 4] = [
    "Expr.list.contains",
    "Expr.list.count_matches",
    "Expr.arr.contains",
    "Expr.arr.count_matches",
];

#[derive(Default)]
struct Elements {
    column: Option<Column>,
    method: Option<&'static str>,
    element: Option<Value>,
}

#[test]
fn an_element_of_a_list_or_an_array_of_structs_is_what_polars_says() {
    let mut elements = Choices::new("element");
    for set in FIELDS {
        let (column, _) = made("Struct", set);
        elements = elements.with(
            format!("the first of {}", column.label),
            doc::column_then(&column.name, vec![doc::call("Expr.first", json!({}))]),
        );
    }
    let elements = elements.with("a null", null());
    Grid::new("struct-lists-elements")
        .axis(
            columns("column", &["List", "Array"], &FIELDS),
            |point: &mut Elements, column| point.column = Some(column.clone()),
        )
        .axis(
            Choices::of("method", OF_AN_ELEMENT.map(|method| (method, method))),
            |point, method| point.method = Some(*method),
        )
        .axis(elements, |point, element| {
            point.element = Some(element.clone());
        })
        .judge(|point| {
            let column = point.column.as_ref().expect("a column");
            let method = point.method.expect("a method");
            let parameter = if method.ends_with("contains") {
                "item"
            } else {
                "element"
            };
            let element = point.element.clone().expect("an element");
            judged(question(), || {
                let call = doc::call(method, json!({ parameter: element }));
                case(
                    Context::step(Outer::Select),
                    Ok(doc::column_then(&column.name, vec![call])),
                )
            })
        })
        .assert_agree(&known_elements(), 1);
}

fn known_elements() -> Vec<Known<Cell>> {
    vec![
        Known::new(
            Cell::CannotTellPolarsAllows,
            Pattern::new(),
            "the walk does not judge two values whose `Struct`s have other fields (#893)",
        )
        .saying("`Struct`s with different fields"),
    ]
}
