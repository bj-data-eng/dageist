//! The grids of this file hold to Polars the methods of the `cat` namespace. They check that the
//! walk and Polars both allow or both refuse the step of each cell, and that the dtype the walk
//! gives is the one Polars gives.
//!
//! What Python does before it asks Polars, as `expr/categorical.py` reads: it takes a string
//! literal as the prefix of `starts_with` and the suffix of `ends_with`, an integer as the offset
//! and an unsigned integer as the length of `slice`, and a dtype as that of `to`.
//!
//! What the grids cross:
//!
//! - each method on a column of every class and dtype of the world, in each of its forms;
//! - in `cat-contexts`, each context of the tables, a window that does not join and one that does,
//!   and a pivot's aggregate, on a `Categorical`, two `Enum`s of other categories, a `Categorical`
//!   of named categories and two dtypes that none takes;
//! - the strings of `starts_with` and `ends_with` in the categories and outside them, and the
//!   offsets and lengths of `slice`;
//! - `to` with each dtype that it takes and some that it does not, `strict` or not, on every
//!   receiver, followed by calls that read the categories it gives and calls that compare them;
//! - `physical` of an `Enum` on each side of each bound of its physical dtype, and of named
//!   categories of each physical dtype.
//!
//! Each grid crosses the in-memory engine and the streaming engine, on a table with rows and on
//! one with none.
//!
//! What the axes leave out, and why:
//!
//! - `to` with the dtype `Categorical` and `strict` set or left true: which code is a category of a
//!   `Categorical` depends on the categorical columns that the process holds, so what Polars says
//!   of a code is no fact of the call;
//! - the engine that Polars picks for a lazy frame, which is the streaming engine.

use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::judge::{Kind, Outcome};
use dageist_polars_fuzz::world::{Column, World, name_of};
use polars::prelude::{
    CategoricalPhysical, Categories, DataFrame, DataType, FrozenCategories, NamedFrom, Series,
};
use serde_json::{Value, json};

use super::binning::{
    Binned, Point, a_string_fills_an_enum, comparisons, engines, every_form, integer, judged_by,
    known_of_the_contexts, select_only,
};
use super::rolling::{ExpressionContext, Form, known_unbuildable};

fn cat_grid(name: &'static str) -> Grid<Point> {
    Grid::<Point>::new(name).axis(engines(), |point, engine| point.engine = *engine)
}

fn judged_cat(point: &Point) -> Judged<Outcome> {
    judged_by(point, |question, case| question.judge(case))
}

fn method(entry: &'static str, arguments: Value) -> Binned {
    Binned::new(entry, arguments)
}

/// Each method of the namespace but `to`, with its required arguments.
fn methods() -> Choices<Binned> {
    let string = |value: &str| json!({ "string": value });
    Choices::of(
        "method",
        [
            ("cat.len_bytes", method("Expr.cat.len_bytes", json!({}))),
            ("cat.len_chars", method("Expr.cat.len_chars", json!({}))),
            (
                "cat.starts_with",
                method("Expr.cat.starts_with", json!({ "prefix": string("1") })),
            ),
            (
                "cat.ends_with",
                method("Expr.cat.ends_with", json!({ "suffix": string("1") })),
            ),
            (
                "cat.slice",
                method("Expr.cat.slice", json!({ "offset": integer(0) })),
            ),
            ("cat.physical", method("Expr.cat.physical", json!({}))),
            (
                "cat.to",
                method(
                    "Expr.cat.to",
                    json!({
                        "dtype": { "dtype": "Enum(categories=['1', '3'])" },
                        "strict": { "boolean": false },
                    }),
                ),
            ),
        ],
    )
}

fn receivers_grid() -> Verdicts<Outcome> {
    cat_grid("cat-receivers")
        .axis(select_only(), |point, context| {
            point.expression_context = Some(*context);
        })
        .axis(methods(), |point, call| point.call = Some(call.clone()))
        .axis(World::get().columns_of_run("receiver"), |point, column| {
            point.receiver = column.clone()
        })
        .axis(every_form(), |point, form| point.form = *form)
        .judge(judged_cat)
}

/// The columns of categories of the world, and two dtypes that no method of the namespace but
/// `to` takes.
fn own_receivers() -> Choices<Column> {
    let mut axis = Choices::new("receiver");
    for label in [
        "Categorical",
        "Enum",
        "Enum reversed",
        "Categorical named",
        "Int64",
        "String",
    ] {
        axis = axis.with(label, World::get().column(label).clone());
    }
    axis.leave_out(
        "every other class",
        "the grid of the receivers crosses every class and form",
    )
}

fn contexts_grid() -> Verdicts<Outcome> {
    cat_grid("cat-contexts")
        .axis(ExpressionContext::axis("context"), |point, context| {
            point.expression_context = Some(*context);
        })
        .axis(methods(), |point, call| point.call = Some(call.clone()))
        .axis(own_receivers(), |point, column| {
            point.receiver = column.clone();
        })
        .axis(Form::axis("form"), |point, form| point.form = *form)
        .judge(judged_cat)
}

/// The strings and the integers that the methods of the namespace take.
fn arguments() -> Choices<Binned> {
    let mut axis = Choices::new("call");
    for string in ["1", "3", "zz", ""] {
        for (name, entry, parameter) in [
            ("starts_with", "Expr.cat.starts_with", "prefix"),
            ("ends_with", "Expr.cat.ends_with", "suffix"),
        ] {
            let mut given = json!({});
            given[parameter] = json!({ "string": string });
            axis = axis.with(format!("cat.{name}('{string}')"), method(entry, given));
        }
    }
    for offset in [-9, -1, 0, 1, 9] {
        for length in [None, Some(-1), Some(0), Some(1), Some(9)] {
            let mut given = json!({ "offset": integer(offset) });
            let mut label = format!("cat.slice({offset})");
            if let Some(length) = length {
                given["length"] = integer(length);
                label = format!("cat.slice({offset}, length={length})");
            }
            axis = axis.with(label, method("Expr.cat.slice", given));
        }
    }
    axis
}

fn arguments_grid() -> Verdicts<Outcome> {
    cat_grid("cat-arguments")
        .axis(select_only(), |point, context| {
            point.expression_context = Some(*context);
        })
        .axis(arguments(), |point, call| point.call = Some(call.clone()))
        .axis(own_receivers(), |point, column| {
            point.receiver = column.clone();
        })
        .axis(Form::axis("form"), |point, form| point.form = *form)
        .judge(judged_cat)
}

/// The dtypes `to` is given, each with `strict` where it is given.
fn targets() -> Choices<Binned> {
    let to = |dtype: &str, strict: Option<bool>| {
        let mut arguments = json!({ "dtype": { "dtype": dtype } });
        if let Some(strict) = strict {
            arguments["strict"] = json!({ "boolean": strict });
        }
        method("Expr.cat.to", arguments)
    };
    let mut axis = Choices::new("dtype");
    axis = axis.with("Categorical, strict False", to("Categorical", Some(false)));
    for (label, dtype) in [
        ("Enum of four", "Enum(categories=['a', 'b', 'c', 'd'])"),
        ("Enum of one", "Enum(categories=['a'])"),
    ] {
        for (strict_label, strict) in [
            ("", None),
            (", strict True", Some(true)),
            (", strict False", Some(false)),
        ] {
            axis = axis.with(format!("{label}{strict_label}"), to(dtype, strict));
        }
    }
    for dtype in ["String", "Int64", "List(Categorical)"] {
        axis = axis.with(dtype, to(dtype, None));
    }
    axis.leave_out(
        "Categorical with strict set or left True",
        "which code of a `Categorical` is a category depends on the categorical columns that the \
         process holds",
    )
}

/// What follows `to`: nothing, a call that reads the categories it gives, or one that compares
/// them.
fn followers() -> Choices<Vec<Value>> {
    let mut axis = Choices::of(
        "followed by",
        [
            ("nothing", Vec::new()),
            (
                "cat.physical",
                vec![dageist_polars_fuzz::doc::call(
                    "Expr.cat.physical",
                    json!({}),
                )],
            ),
            (
                "cat.len_bytes",
                vec![dageist_polars_fuzz::doc::call(
                    "Expr.cat.len_bytes",
                    json!({}),
                )],
            ),
        ],
    );
    for (label, after) in comparisons("a") {
        axis = axis.with(label, after);
    }
    axis
}

fn to_grid() -> Verdicts<Outcome> {
    cat_grid("cat-to")
        .axis(select_only(), |point, context| {
            point.expression_context = Some(*context);
        })
        .axis(targets(), |point, call| point.call = Some(call.clone()))
        .axis(World::get().columns_of_run("receiver"), |point, column| {
            point.receiver = column.clone()
        })
        .axis(every_form(), |point, form| point.form = *form)
        .axis(followers(), |point, after| point.after = after.clone())
        .judge(judged_cat)
}

/// A column of three rows of the dtype `dtype`, made of the strings `"0"`, a null and `"1"`.
fn column_of(label: &str, dtype: DataType) -> (Column, DataFrame) {
    let name = name_of(label);
    let series = Series::new(name.as_str().into(), [Some("0"), None, Some("1")])
        .cast(&dtype)
        .expect("a value of the categories");
    let table = DataFrame::new(3, vec![series.into()]).expect("a column");
    let class = dageist_catalog::allowed::Representative::of(
        &dageist_polars::polars_types::from_polars_dtype(&dtype),
    );
    (
        Column {
            label: label.to_owned(),
            name,
            dtype,
            class,
        },
        table,
    )
}

/// `Enum`s on each side of each bound of the physical dtype, and named categories of each.
fn bounds() -> Choices<(Column, DataFrame)> {
    let enumeration = |count: usize| {
        let categories: Vec<String> = (0..count).map(|at| at.to_string()).collect();
        DataType::from_frozen_categories(
            FrozenCategories::new(categories.iter().map(String::as_str))
                .expect("categories that differ"),
        )
    };
    let mut axis = Choices::new("receiver");
    for count in [2, 255, 256, 1_000, 1_001, 65_535, 65_536] {
        let label = format!("Enum of {count}");
        axis = axis.with(label.clone(), column_of(&label, enumeration(count)));
    }
    for (word, physical) in [
        ("UInt8", CategoricalPhysical::U8),
        ("UInt16", CategoricalPhysical::U16),
        ("UInt32", CategoricalPhysical::U32),
    ] {
        let label = format!("Categorical of {word}");
        let dtype = DataType::from_categories(Categories::new(
            format!("bounds_{word}").into(),
            "".into(),
            physical,
        ));
        axis = axis.with(label.clone(), column_of(&label, dtype));
    }
    axis
}

fn bounds_grid() -> Verdicts<Outcome> {
    cat_grid("cat-physical-bounds")
        .axis(select_only(), |point, context| {
            point.expression_context = Some(*context);
        })
        .axis(
            Choices::of(
                "method",
                [("cat.physical", method("Expr.cat.physical", json!({})))],
            ),
            |point, call| point.call = Some(call.clone()),
        )
        .axis(bounds(), |point, (column, table)| {
            point.receiver = column.clone();
            point.table = Some(table.clone());
        })
        .judge(judged_cat)
}

fn known() -> Vec<Known<Kind>> {
    known_unbuildable()
}

/// The words of what `cat.to` refuses of the values it is given where there are some.
const NOT_A_CODE: [&str; 2] = ["cannot cast categorical types", "casting from BinaryView"];

/// The line of a null literal of a dtype that `to` refuses the values of.
fn null_casts_nothing(method: Pattern) -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        method.is("form", "a null with a dtype").one_of(
            "receiver",
            [
                "Binary",
                "Categorical",
                "Categorical named",
                "Enum",
                "Enum reversed",
            ],
        ),
        "a null holds no value to cast, so Polars refuses nothing of a null literal whatever its \
         dtype is, where the tables measured a column with values: the data decide",
    )
    .saying_one_of(&NOT_A_CODE)
}

/// The line of a `String`, which `to` of the walk refuses and Polars takes.
fn a_string_holds_no_codes(method: Pattern) -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        method.is("receiver", "String"),
        "Polars takes a `String` as codes, so that a string that is no number becomes a null with \
         no error: stricter by design",
    )
    .saying("rule cat-to-takes-codes")
}

fn known_receivers() -> Vec<Known<Kind>> {
    let mut known = known();
    known.extend([
        null_casts_nothing(Pattern::new().is("method", "cat.to")),
        a_string_holds_no_codes(Pattern::new().is("method", "cat.to")),
    ]);
    known
}

fn known_to() -> Vec<Known<Kind>> {
    let mut known = known();
    known.extend([
        a_string_fills_an_enum(),
        null_casts_nothing(Pattern::new()),
        a_string_holds_no_codes(Pattern::new()),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of("dtype", ["Enum of one", "Enum of one, strict True"]),
            "a code past the last category is refused by the rows where `strict` is true, which \
             the values decide",
        )
        .saying("found invalid category value"),
    ]);
    known
}

fn known_contexts() -> Vec<Known<Kind>> {
    let mut known = known_of_the_contexts(&[
        "rule cat-method-takes-categories",
        "cannot cast categorical types",
        "expected an Enum or Categorical type",
    ]);
    known.push(a_string_holds_no_codes(
        Pattern::new().is("method", "cat.to"),
    ));
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("context", "filter > condition.value")
                .one_of("method", ["cat.starts_with", "cat.ends_with"]),
            "the walk refuses a condition that gives the predicate of a filter and a null for the \
             other rows by the rule filter-predicate-is-boolean, whatever the call is: Polars \
             accepts the condition as a Boolean, and the call is not why it is refused",
        )
        .saying("rule filter-predicate-is-boolean"),
    );
    known
}

#[test]
fn each_class_of_receiver_of_a_cat_method_is_what_polars_says() {
    receivers_grid().assert_agree(&known_receivers(), 500);
}

#[test]
fn each_context_of_a_cat_method_is_what_polars_says() {
    contexts_grid().assert_agree(&known_contexts(), 1000);
}

#[test]
fn each_string_and_integer_of_a_cat_method_is_what_polars_says() {
    arguments_grid().assert_agree(&known(), 300);
}

#[test]
fn each_dtype_of_cat_to_is_what_polars_says() {
    to_grid().assert_agree(&known_to(), 500);
}

#[test]
fn physical_gives_the_dtype_polars_gives_on_each_side_of_each_bound() {
    bounds_grid().assert_agree(&known(), 10);
}
