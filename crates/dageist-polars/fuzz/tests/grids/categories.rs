//! The grids of this file hold to Polars the calls that read a `Categorical` or an `Enum` column,
//! whose outcomes the categories of the dtype decide. They check that the walk and Polars both
//! allow or both refuse the step of each cell, and that the class the walk gives at each location
//! of an allowed step is the dtype Polars resolves there.
//!
//! The columns are a `Categorical` of the global categories and one of named categories, two
//! `Enum` dtypes of other categories, a `String`, and lists and arrays of these; the grids of the
//! results of calls read lists of arrays and arrays of lists as well. They are built here, apart
//! from the world's, with the categories `"1"` and `"3"`, so that `"1"` is a category of every one
//! of them and `"zz"` of none.
//!
//! What the grids cross:
//!
//! - every expression parameter of every method of an expression, on each column, given each form
//!   of a string literal, in the categories and outside them, as the argument and as the receiver
//!   of the call, in a select and in the aggregates of a group;
//! - every expression parameter of every method on each column, given each column as it is, its
//!   first value and its values gathered into one list;
//! - `is_in` of a connected list of each column's values;
//! - every function of expressions given two of the columns, literals and `Struct`s of an `Enum`;
//! - every function of expressions that puts its values in one dtype, given three of them;
//! - every Boolean and choice option of a call of two values, on two columns of the same categories
//!   and two of others;
//! - a condition of two of the columns, literals and `Struct`s of an `Enum`, with `otherwise`,
//!   without it and in a chain, followed by each of a few calls that read what it gives;
//! - every method of an expression, its needed arguments filled, on each column, followed by each
//!   of a few calls that read the categories of what it gives;
//! - a field read of what makes a `Struct` of categorical values, followed by each of those calls;
//! - a string literal cast to each dtype of categories;
//! - a strict replacement with a `return_dtype`;
//! - `pivot` with `on_columns` of each dtype of categories, and an aggregate that reads
//!   `element()`;
//! - the listed calls of the three rules of the categories, in each of Polars' engines, on a table
//!   with rows and on one with none;
//! - a call that a rule of the categories decides, or that reads the dtype, after the result of
//!   each function of expressions and of each expression parameter of each method, given a `String`
//!   and a value of categories in both orders, or two values of categories, arrays and lists of
//!   arrays among them, and calls that are given that result;
//! - `repeat` and `polars.struct` given each of a few dtypes, with each of those calls;
//! - an `Enum` of as many categories as the walk carries, and of one more, given a literal in the
//!   categories and one outside them.
//!
//! The grids of the steps on two tables cross the same columns of the world: see `concat.rs`,
//! `update.rs`, `frame_reshape.rs`, `join_asof.rs` and `join_keys.rs`.

use dageist_catalog::allowed::{Context, Outer};
use dageist_catalog::{Applies, Entry, Kind, Role, Shape};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern};
use dageist_polars_fuzz::axes::{self, Param, TableRows, shaped};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc;
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind as Cell, Outcome, Question};
use dageist_polars_fuzz::world::{Column, World, name_of};
use polars::prelude::{
    CategoricalPhysical, Categories, DataFrame, DataType, Engine, FrozenCategories, NamedFrom,
    Series,
};
use serde_json::{Map, Value, json};

/// A category of every `Enum` and `Categorical` column of these grids.
const IN: &str = "1";
/// A string that is a category of none.
const OUT: &str = "zz";

/// The words of a cell that is not asked of Polars: `arctan2` of a `Struct` overflows its stack.
const ARCTAN2_OF_A_STRUCT: &str = "arctan2 of a struct ends the process Polars is asked in";

/// A form of `is_in` that Polars deprecates.
const IS_IN: &str = "Polars takes a value of `is_in` that is not one level deeper than the \
    expression and deprecates it, which the rule is-in-takes-a-list refuses by design";

/// A call that Polars plans with one dtype and gives another for.
const PLANNED: &str = "Polars plans one dtype at schema resolution and gives another at \
    execution here, which the tables record as a refusal: a Polars bug candidate (#292)";

/// A string literal that fills an `Enum`.
const ENUM_FILL: &str = "Polars plans a `String` for a `String` literal that fills an `Enum` and \
    gives the `Enum` at execution, and a later step then fails or panics: a Polars bug \
    candidate (#292). The rule refuses the literal whether or not a later step reads it";

/// A string that is no category, compared or filled on a table of no rows, on which Polars casts
/// no value.
const NO_ROWS_CAST: &str = "Polars casts no string literal on a table of no rows here, which the \
    rule refuses whatever the rows are (#621)";

/// Values of other categories on a table of no rows.
const NO_ROWS_COMPARED: &str = "Polars compares and fills no values on a table of no rows here, \
    which the rule refuses whatever the rows are (#621)";

/// A string that is no category, which Polars takes with no error.
const NO_CATEGORY: &str = "Polars takes a string that is no category of the `Enum` here with no \
    error, and gives a null for it or the place of the first null, which the rule refuses by \
    design (#621)";

/// The words of the walk where a column of these grids is a list of arrays or an array of lists.
const LIST_OF_ARRAYS_HAS_NO_CLASS: &str = "a list of arrays or an array of lists has no class, so \
    the walk cannot tell what a call gives of one, or given one (#237)";

/// The reads that give the result to `eq` of a column that has no class.
const GIVEN_TO_EQ_OF_NO_CLASS: [&str; 2] = [
    "given to eq of a List of Array of Enum",
    "given to eq of an Array of List of Enum",
];

/// Every refusal answers, the rows are executed, and the classes are held to Polars. A step that
/// the walk cannot tell for a dtype it does not know is not taken to allow it.
fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Execution)
        .with_dtypes()
        .cannot_tell(|words| words.contains("is not known"))
}

fn enumeration(words: &[&str]) -> DataType {
    DataType::from_frozen_categories(
        FrozenCategories::new(words.iter().copied()).expect("categories that differ"),
    )
}

fn named() -> DataType {
    DataType::from_categories(Categories::new(
        "n".into(),
        "".into(),
        CategoricalPhysical::U8,
    ))
}

fn strings(rows: &[Option<&str>], name: &str) -> Series {
    Series::new(name.into(), rows)
}

/// The rows of a `List` of `Array`s of two values, or of an `Array` of two `List`s of one value: a
/// value, a null and a value, as [`made`] makes them.
fn nested(name: &str, array_outside: bool) -> Series {
    let inner = |words: &[&str]| {
        Series::new(
            "".into(),
            words.iter().map(|word| Some(*word)).collect::<Vec<_>>(),
        )
    };
    let row = |words: &[&[&str]]| {
        Series::new(
            "".into(),
            words
                .iter()
                .map(|words| Some(inner(words)))
                .collect::<Vec<_>>(),
        )
    };
    let rows = if array_outside {
        [
            Some(row(&[&["1"], &["3"]])),
            None,
            Some(row(&[&["3"], &["1"]])),
        ]
    } else {
        [Some(row(&[&["1", "3"]])), None, Some(row(&[&["3", "1"]]))]
    };
    Series::new(name.into(), rows)
}

/// The column `label` of the dtype `dtype`: a value `"1"`, a null and a value `"3"`, and lists and
/// arrays of them, and of those.
fn made(label: &str, dtype: &DataType) -> (Column, Series) {
    let name = name_of(label);
    let values = match dtype {
        DataType::List(inner) if matches!(**inner, DataType::Array(..)) => nested(&name, false),
        DataType::Array(inner, _) if matches!(**inner, DataType::List(..)) => nested(&name, true),
        DataType::List(_) | DataType::Array(..) => {
            let array = matches!(dtype, DataType::Array(..));
            let last = if array {
                strings(&[Some("3"), Some("1")], "")
            } else {
                strings(&[Some("3")], "")
            };
            let rows = [Some(strings(&[Some("1"), Some("3")], "")), None, Some(last)];
            Series::new(name.as_str().into(), rows)
        }
        _ => strings(&[Some("1"), None, Some("3")], &name),
    };
    let values = values.cast(dtype).expect("strings cast to the dtype");
    let column = Column {
        label: label.to_owned(),
        name,
        dtype: dtype.clone(),
        class: None,
    };
    (column, values)
}

/// The dtypes of the columns, each by its label.
fn dtypes() -> Vec<(&'static str, DataType)> {
    let global = DataType::from_categories(Categories::global());
    let ordered = enumeration(&["1", "3"]);
    let reversed = enumeration(&["3", "1"]);
    let list = |dtype: &DataType| DataType::List(Box::new(dtype.clone()));
    vec![
        ("Categorical", global.clone()),
        ("Categorical named", named()),
        ("Enum", ordered.clone()),
        ("Enum reversed", reversed),
        ("String", DataType::String),
        ("List of Categorical", list(&global)),
        ("List of Enum", list(&ordered)),
        ("Array of Categorical", DataType::Array(Box::new(global), 2)),
        ("Array of Enum", DataType::Array(Box::new(ordered), 2)),
    ]
}

/// The columns of these grids that hold categories, as an axis named `name`.
fn columns(name: &'static str) -> Choices<Column> {
    Choices::of(
        name,
        dtypes()
            .into_iter()
            .filter(|(_, dtype)| *dtype != DataType::String)
            .map(|(label, dtype)| (label, made(label, &dtype).0)),
    )
}

/// Whether a column holds categories.
fn is_categorical(column: &Column) -> bool {
    fn leaf(dtype: &DataType) -> bool {
        match dtype {
            DataType::Categorical(..) | DataType::Enum(..) => true,
            DataType::List(inner) | DataType::Array(inner, _) => leaf(inner),
            _ => false,
        }
    }
    leaf(&column.dtype)
}

/// Each pair of the columns of which one holds categories, as an axis named `name`.
fn column_pairs(name: &'static str) -> Choices<(Column, Column)> {
    let held: Vec<Column> = dtypes()
        .into_iter()
        .map(|(label, dtype)| made(label, &dtype).0)
        .collect();
    let mut pairs = Vec::new();
    for one in &held {
        for other in &held {
            if is_categorical(one) || is_categorical(other) {
                pairs.push((
                    format!("{} beside {}", one.label, other.label),
                    (one.clone(), other.clone()),
                ));
            }
        }
    }
    Choices::of(name, pairs)
}

/// The table of the helper columns and the columns of these grids, `extra` among them.
fn table_with(extra: &[(&str, DataType)]) -> DataFrame {
    let mut frame = World::get().of(&[]);
    for (label, dtype) in dtypes().iter().chain(extra) {
        let (_, values) = made(label, dtype);
        frame.with_column(values.into()).expect("three rows");
    }
    frame
}

fn table() -> DataFrame {
    static TABLE: std::sync::LazyLock<DataFrame> = std::sync::LazyLock::new(|| table_with(&[]));
    TABLE.clone()
}

/// The contexts a cell is asked in.
fn places() -> Choices<Context> {
    Choices::of(
        "context",
        [
            ("select", Context::step(Outer::Select)),
            ("agg", Context::step(Outer::Aggregate)),
        ],
    )
}

fn literal(value: Value, dtype: Option<&str>) -> Value {
    let mut arguments = json!({ "value": value });
    if let Some(dtype) = dtype {
        arguments["dtype"] = doc::dtype(dtype);
    }
    doc::expression_from(doc::call("polars.lit", arguments), Vec::new())
}

fn word(word: &str) -> Value {
    literal(json!({ "string": word }), None)
}

fn list_of(word: &str) -> Value {
    literal(json!({ "list": [{ "string": word }] }), None)
}

fn followed(expression: Value, entry: &str, arguments: Value) -> Value {
    doc::then(expression, [doc::call(entry, arguments)])
}

/// The forms of a string literal: the value in the categories and outside them, given no dtype,
/// given `String`, under another name, cast to `String`, as a list, and its first value, which is
/// no literal to Polars.
fn literals() -> Choices<Value> {
    let renamed = |value: &str| {
        followed(
            word(value),
            "Expr.alias",
            json!({ "name": doc::string("q") }),
        )
    };
    let cast = |value: &str| {
        followed(
            word(value),
            "Expr.cast",
            json!({ "dtype": doc::dtype("String") }),
        )
    };
    Choices::of(
        "literal",
        [
            ("in", word(IN)),
            ("out", word(OUT)),
            (
                "out given String",
                literal(json!({ "string": OUT }), Some("String")),
            ),
            (
                "null given String",
                literal(json!({ "boolean": null }), Some("String")),
            ),
            ("in renamed", renamed(IN)),
            ("out renamed", renamed(OUT)),
            ("in cast to String", cast(IN)),
            ("out cast to String", cast(OUT)),
            ("list in", list_of(IN)),
            ("list out", list_of(OUT)),
            (
                "list in given List(Categorical)",
                literal(
                    json!({ "list": [{ "string": IN }] }),
                    Some("List(Categorical)"),
                ),
            ),
            (
                "list in given List(Enum)",
                literal(
                    json!({ "list": [{ "string": IN }] }),
                    Some("List(Enum(categories=['1', '3']))"),
                ),
            ),
            (
                "a number given String",
                literal(json!({ "integer": 65_535 }), Some("String")),
            ),
            ("first of out", followed(word(OUT), "Expr.first", json!({}))),
        ],
    )
}

/// A column of the dtype `String` under the name of `column`: what fills the other parameters of
/// a call with string literals.
fn as_strings(column: &Column) -> Column {
    Column {
        dtype: DataType::String,
        ..column.clone()
    }
}

/// `param`'s method after `receiver`, given `argument` as the parameter.
fn method(
    param: &Param,
    receiver: Value,
    argument: &Value,
    column: &Column,
) -> Result<Value, String> {
    let mut arguments = axes::arguments(param, argument, &as_strings(column))?;
    // A shift by 0 keeps every value and fills none, so the fill is given a shift by 1.
    if param.method() == "Expr.shift" && param.name() == "fill_value" {
        arguments["n"] = doc::integer_literal(1);
    }
    Ok(followed(receiver, param.method(), arguments))
}

fn case(
    context: Context,
    expression: Result<Value, String>,
) -> Result<dageist_polars_fuzz::judge::Case, String> {
    contexts::at_with(context, expression?, table(), World::get().other().clone())
}

#[derive(Default)]
struct Literals {
    column: Option<Column>,
    parameter: Option<Param>,
    literal: Option<Value>,
    literal_first: bool,
    context: Option<Context>,
}

/// The expression parameters whose values Polars puts beside those the method follows, or beside
/// each other: a count, an index, a share and a key a call orders or groups by are read by their
/// own dtypes and meet no category.
fn parameters(name: &'static str) -> Choices<Param> {
    axes::expression_parameters(name).keep_unless(|_, param| {
        (param.role().is_a_count()
            || param.role() == Role::Share
            || matches!(
                param.name(),
                "by" | "more_by" | "partition_by" | "order_by" | "more_exprs" | "k" | "n" | "index"
            ))
        .then(|| "its values are read by their own dtype and meet no category; the grid of each method on \
             each column holds the categories that the call gives"
                .to_owned())
    })
}

fn literal_cells() -> Grid<Literals> {
    Grid::new("categorical-literals")
        .axis(columns("column"), |point: &mut Literals, column| {
            point.column = Some(column.clone());
        })
        .axis(parameters("parameter"), |point, parameter| {
            point.parameter = Some(*parameter);
        })
        .axis(literals(), |point, literal| {
            point.literal = Some(literal.clone());
        })
        .axis(axes::orders("order"), |point, first| {
            point.literal_first = *first;
        })
        .axis(places(), |point, context| point.context = Some(*context))
}

#[test]
fn a_string_literal_beside_a_categorical_or_an_enum_is_what_polars_says() {
    literal_cells()
        .judge(|point| {
            let column = point.column.as_ref().expect("a column");
            let literal = point.literal.as_ref().expect("a literal");
            let parameter = point.parameter.as_ref().expect("a parameter");
            let expression = if point.literal_first {
                method(
                    parameter,
                    literal.clone(),
                    &doc::column(&column.name),
                    column,
                )
            } else {
                method(parameter, doc::column(&column.name), literal, column)
            };
            question().judge(case(point.context.expect("a context"), expression))
        })
        .assert_agree(&known_literals(), 1);
}

fn known_literals() -> Vec<Known<Cell>> {
    let walk = |pattern: Pattern, reason, words| {
        Known::new(Cell::WalkRefusesOnly, pattern, reason).saying(words)
    };
    let polars = |pattern: Pattern, reason, words| {
        Known::new(Cell::PolarsRefusesOnly, pattern, reason).saying(words)
    };
    let first_of_a_literal = || Pattern::new().is("literal", "first of out");
    let literal_first = || Pattern::new().is("order", "the literal first");
    let nested_of_categories = [
        "List of Categorical",
        "List of Enum",
        "Array of Categorical",
        "Array of Enum",
    ];
    let mut known = vec![
        walk(
            Pattern::new().is("parameter", "Expr.is_in(other)"),
            IS_IN,
            "rule is-in-takes-a-list",
        ),
        walk(
            Pattern::new().one_of(
                "parameter",
                ["Expr.fill_null(value)", "Expr.shift(fill_value)"],
            ),
            ENUM_FILL,
            "rule enum-fill-takes-no-string-literal",
        ),
        walk(
            Pattern::new().one_of(
                "parameter",
                [
                    "Expr.index_of(element)",
                    "Expr.shift(fill_value)",
                    "Expr.extend_constant(value)",
                    "Expr.list.set_union(other)",
                    "Expr.list.set_symmetric_difference(other)",
                ],
            ),
            NO_CATEGORY,
            "rule enum-literal-is-a-category",
        ),
        walk(
            Pattern::new().is("literal", "null given String"),
            "the tables read a null literal given `String` as a `String` column, which Polars \
             casts no list or array to (#228)",
            "cannot cast",
        ),
        walk(
            Pattern::new()
                .is("literal", "null given String")
                .is("parameter", "Expr.extend_constant(value)"),
            "the tables read a null literal given `String` as a `String` column, which Polars \
             casts no list to (#228)",
            "to list type is not supported",
        ),
        walk(
            Pattern::new()
                .is("literal", "null given String")
                .is("parameter", "Expr.replace_strict(old)"),
            "the tables read a null literal given `String` as a `String` column, which Polars \
             finds no supertype of beside a list (#228)",
            "failed to determine supertype",
        ),
        walk(
            Pattern::new()
                .contains_one_of("parameter", ["Expr.replace("])
                .contains_one_of("literal", ["list"]),
            "the tables read a list literal as a column of lists, where it is one value (#258)",
            "must be a scalar value",
        ),
        walk(
            Pattern::new()
                .contains_one_of("parameter", ["Expr.replace_strict("])
                .contains_one_of("literal", ["list"]),
            "the tables read a list literal as a column of lists, where it is one value (#258)",
            "must be a scalar value",
        ),
        walk(
            Pattern::new()
                .is("parameter", "Expr.shift(fill_value)")
                .one_of("column", nested_of_categories)
                .contains_one_of("literal", ["list"]),
            "the tables measured the fill of a list or an array with a numeric value, which \
             Polars casts to neither, where the list literal is one value of the column's dtype \
             (#258)",
            "casting from",
        ),
        walk(
            Pattern::new()
                .is("parameter", "Expr.replace_strict(old)")
                .contains_one_of("literal", ["list in given"]),
            "the tables read a list literal as a column of lists, where it is one value (#258)",
            "failed to determine supertype of list",
        ),
        walk(
            Pattern::new()
                .is("literal", "null given String")
                .one_of("column", ["Array of Categorical", "Array of Enum"]),
            "the tables read a null literal given `String` as a `String` column, which Polars \
             casts no array to (#228)",
            "to FixedSizeList",
        ),
        polars(
            Pattern::new()
                .one_of("column", ["Array of Categorical", "Array of Enum"])
                .contains_one_of("literal", ["list"]),
            "a list literal of one value is no element of an `Array` of two, and the walk does \
             not read the width of a list literal (#258)",
            "not all elements have the specified width",
        ),
        walk(
            Pattern::new()
                .is("parameter", "Expr.replace_strict(default)")
                .is("order", "the literal first"),
            "a strict replacement that follows a literal and is given the column as its default, \
             of more values than the literal, is allowed by Polars, which the rule \
             replacement-values-match-in-number refuses (#252)",
            "rule replacement-values-match-in-number",
        ),
        walk(
            Pattern::new()
                .is("parameter", "Expr.fill_null(value)")
                .is("literal", "first of out"),
            PLANNED,
            "the schema says",
        ),
        polars(
            Pattern::new().contains_one_of("parameter", ["count_matches"]),
            "Polars compares no categorical value with a null given `String`: a Polars bug \
             candidate (#292)",
            "cannot compare categorical with null",
        ),
        polars(
            first_of_a_literal(),
            "the first value of a literal is no literal that the walk reads, so it judges it as a \
             `String`; Polars casts it to the `Enum` and refuses a value that is no category \
             (#258)",
            "conversion from `str` to `enum` failed",
        ),
        polars(
            literal_first().contains_one_of("parameter", ["Expr.str."]),
            "the tables measured a `String` column as the receiver, beside which Polars casts a \
             `Categorical` or `Enum` suffix or prefix, which it does not for a literal (#258)",
            "invalid series dtype: expected `String`",
        ),
        polars(
            literal_first(),
            "the walk does not refuse the column given as a parameter that Polars reads as one \
             value, after a literal in the aggregates of a group (#252)",
            "with a replacement pattern per row",
        ),
        polars(
            literal_first().contains_one_of("parameter", ["Expr.str.replace"]),
            "the walk does not refuse the column given as a parameter that Polars reads as one \
             value, after a literal in the aggregates of a group (#252)",
            "replacement value length",
        ),
        polars(
            literal_first().is("parameter", "Expr.str.replace_all(value)"),
            "the values of the column hold a null, which Polars refuses as the replacement after a \
             literal in the streaming engine with 3 threads or more, and takes with 1 or 2 (#292)",
            "value cannot be 'null'",
        )
        .shared(),
    ];
    known.push(
        Known::new(
            Cell::CannotTellPolarsAllows,
            Pattern::new()
                .is("parameter", "Expr.replace_strict(new)")
                .contains_one_of("literal", ["list"]),
            "a list literal as `new` beside a `default` of one value is two dtypes to the walk, \
             which tells no dtype of the replacement (#258)",
        )
        .saying("is not known"),
    );
    known.push(
        Known::new(
            Cell::DtypeDiffers,
            Pattern::new()
                .is("column", "List of Categorical")
                .is("parameter", "Expr.fill_null(value)"),
            "Polars plans a list of `String` for a list literal that fills a list of \
             `Categorical` and gives the list of `Categorical`, which the walk says: a Polars bug \
             candidate (#292)",
        )
        .saying("the walk gives List(Categorical)"),
    );
    known.push(
        Known::new(
            Cell::DtypeDiffers,
            Pattern::new()
                .is("parameter", "Expr.search_sorted(element)")
                .is("context", "agg"),
            "`search_sorted` gives a list of places for each group, where the walk says one \
             place (#244)",
        )
        .saying("Polars gives List(UInt"),
    );
    known
}

#[derive(Default)]
struct Pairs {
    column: Option<Column>,
    parameter: Option<Param>,
    argument: Option<Column>,
    form: Option<&'static str>,
    context: Option<Context>,
}

/// How a column is given as an argument.
fn forms() -> Choices<&'static str> {
    Choices::of(
        "form",
        [
            ("the column", "column"),
            ("its first value", "first"),
            ("its values in one list", "implode"),
        ],
    )
}

fn argument_of(column: &Column, form: &str) -> Value {
    match form {
        "column" => doc::column(&column.name),
        "first" => doc::column_then(&column.name, vec![doc::call("Expr.first", json!({}))]),
        _ => doc::column_then(&column.name, vec![doc::call("Expr.implode", json!({}))]),
    }
}

#[test]
fn a_column_of_other_categories_beside_a_categorical_or_an_enum_is_what_polars_says() {
    Grid::new("categorical-pairs")
        .axis(
            column_pairs("columns"),
            |point: &mut Pairs, (column, argument)| {
                point.column = Some(column.clone());
                point.argument = Some(argument.clone());
            },
        )
        .axis(parameters("parameter"), |point, parameter| {
            point.parameter = Some(*parameter);
        })
        .axis(forms(), |point, form| point.form = Some(*form))
        .axis(places(), |point, context| point.context = Some(*context))
        .judge(|point| {
            let column = point.column.as_ref().expect("a column");
            let argument = argument_of(
                point.argument.as_ref().expect("an argument"),
                point.form.expect("a form"),
            );
            let expression = method(
                point.parameter.as_ref().expect("a parameter"),
                doc::column(&column.name),
                &argument,
                column,
            );
            question().judge(case(point.context.expect("a context"), expression))
        })
        .assert_agree(&known_pairs(), 1);
}

fn known_pairs() -> Vec<Known<Cell>> {
    let walk = |pattern: Pattern, reason, words| {
        Known::new(Cell::WalkRefusesOnly, pattern, reason).saying(words)
    };
    let parameter = |label: &'static str| Pattern::new().is("parameter", label);
    let shift = || parameter("Expr.shift(fill_value)");
    let replaced = || {
        Pattern::new().one_of(
            "parameter",
            ["Expr.replace(old)", "Expr.replace_strict(old)"],
        )
    };
    // A column beside itself.
    let itself = || {
        let held = [
            "Categorical",
            "Categorical named",
            "Enum",
            "Enum reversed",
            "List of Categorical",
            "List of Enum",
            "Array of Categorical",
            "Array of Enum",
        ];
        Pattern::new().one_of(
            "columns",
            held.map(|label| format!("{label} beside {label}")),
        )
    };
    vec![
        Known::new(
            Cell::PolarsPanicked,
            Pattern::new()
                .is("parameter", "Expr.shift(fill_value)")
                .is("form", "its values in one list"),
            "the walk cannot tell a shift filled with the values of a column in one list, and \
             Polars panics where it fills categories, or a list or an array of them, with that \
             list (#889)",
        )
        .saying_one_of(&[
            "unable to merge datatypes",
            "should not fail: SchemaMismatch",
        ]),
        walk(
            parameter("Expr.is_in(other)"),
            IS_IN,
            "rule is-in-takes-a-list",
        ),
        walk(
            itself().is("parameter", "Expr.fill_nan(value)"),
            "Polars evaluates no fill of a column by itself, where the tables measured a fill by \
             another column, on which `fill_nan` fails (#292)",
            "`is_not_nan` operation not supported",
        ),
        walk(
            parameter("Expr.fill_null(value)"),
            PLANNED,
            "the schema says Categorical",
        ),
        walk(
            Pattern::new().contains_one_of("parameter", ["Expr.list.set_"]),
            PLANNED,
            "the schema says List(",
        ),
        walk(
            shift(),
            "the tables measured the fill of a list or an array with a numeric value, which \
             Polars casts to neither, where the first value or the values in one list are one \
             value (#258)",
            "casting from Int",
        ),
        walk(
            replaced().contains_one_of("columns", ["List of"]),
            "the tables measured a replacement of a list with `old` of the dtype of the list, of \
             which Polars finds no supertype (#233, #210)",
            "failed to determine supertype of list",
        ),
        walk(
            replaced(),
            "the tables measured `old` as a column, of which the first value and the values in \
             one list are one value (#258)",
            "'old' must be a scalar value",
        ),
        walk(
            replaced().contains_one_of("columns", ["Array of"]),
            "the tables measured a replacement of an array with `old` of the dtype of the array, \
             which Polars casts to no array (#233, #210)",
            "casting from Int",
        ),
        Known::new(
            Cell::PolarsRefusesOnly,
            Pattern::new()
                .one_of(
                    "parameter",
                    ["Expr.extend_constant(value)", "Expr.index_of(element)"],
                )
                .contains_one_of("columns", ["Array of"])
                .is("form", "its values in one list"),
            "the values of a column in one list are as many as the rows, which Polars refuses as \
             an element of an `Array` of two; the walk does not know the count of rows",
        )
        .saying("not all elements have the specified width"),
        Known::new(
            Cell::CannotTellPolarsAllows,
            Pattern::new().is("form", "its values in one list"),
            "the values of a list or an array in one list are a list of lists or of arrays, which \
             has no class, so the walk does not tell the call (#237)",
        )
        .saying("is not known"),
        Known::new(
            Cell::PolarsRefusesOnly,
            Pattern::new().contains_one_of("parameter", ["count_matches"]),
            "Polars compares no categorical value with the null of the values of a group: a Polars \
             bug candidate (#292)",
        )
        .saying("cannot compare categorical with null"),
        Known::new(
            Cell::PolarsRefusesOnly,
            parameter("Expr.str.replace_all(value)"),
            "the values of the column hold a null, which Polars refuses as the replacement",
        )
        .saying("value cannot be 'null'"),
        Known::new(
            Cell::PolarsPanicked,
            parameter("Expr.extend_constant(value)")
                .is("context", "agg")
                .is("form", "its first value"),
            "Polars panics where it extends the categorical values of a group by the first value \
             of a column: a Polars bug candidate (#292)",
        )
        .saying("can not get dtype of"),
        Known::new(
            Cell::DtypeDiffers,
            parameter("Expr.search_sorted(element)").is("context", "agg"),
            "`search_sorted` gives a list of places for each group, where the walk says one \
             place (#244)",
        )
        .saying("Polars gives List(UInt"),
    ]
}

/// The name of the connected list of the values of a column.
const CONNECTED: &str = "values";

#[derive(Default)]
struct Listed {
    columns: Option<(Column, Column)>,
    nulls_equal: Option<Option<bool>>,
    context: Option<Context>,
}

/// `is_in` of a connected list, which the step engine gathers into one list as no other method's.
#[test]
fn a_connected_list_of_each_dtype_looked_up_in_is_what_polars_says() {
    Grid::new("categorical-connected")
        .axis(column_pairs("columns"), |point: &mut Listed, pair| {
            point.columns = Some(pair.clone());
        })
        .axis(
            Choices::of("nulls_equal", [("omitted", None), ("true", Some(true))]),
            |point, set| point.nulls_equal = Some(*set),
        )
        .axis(places(), |point, context| point.context = Some(*context))
        .judge(|point| {
            let (column, other) = point.columns.as_ref().expect("columns");
            let mut arguments = json!({
                "other": doc::expression_from(json!({ "input": CONNECTED }), Vec::new()),
            });
            if let Some(set) = point.nulls_equal.expect("nulls_equal") {
                arguments["nulls_equal"] = doc::boolean(set);
            }
            let expression = followed(doc::column(&column.name), "Expr.is_in", arguments);
            let built = case(point.context.expect("a context"), Ok(expression)).map(|mut case| {
                let (_, values) = made(&other.label, &other.dtype);
                case.connections = Connections::new()
                    .table("other", World::get().other().clone())
                    .list(CONNECTED, values);
                case
            });
            question().judge(built)
        })
        .assert_agree(&known_connected(), 1);
}

fn known_connected() -> Vec<Known<Cell>> {
    let nested = [
        "List of Categorical",
        "List of Enum",
        "Array of Categorical",
        "Array of Enum",
    ];
    vec![
        Known::new(
            Cell::CannotTellPolarsAllows,
            Pattern::new().one_of(
                "columns",
                nested.map(|label| format!("{label} beside {label}")),
            ),
            "a connected list of lists or of arrays in one list is a list of lists, which has no \
             class, so the walk does not tell the call (#237)",
        )
        .saying("is not known"),
        Known::new(
            Cell::WalkRefusesOnly,
            Pattern::new().one_of(
                "columns",
                [
                    "List of Categorical beside Categorical",
                    "List of Enum beside Enum",
                ],
            ),
            IS_IN,
        )
        .saying("rule is-in-takes-a-list"),
    ]
}

/// The values a function or a condition is given: each column and literal, and whether it holds
/// categories.
fn sides() -> Vec<(String, Value, bool)> {
    let mut held: Vec<(String, Value, bool)> = dtypes()
        .into_iter()
        .map(|(label, dtype)| {
            let column = made(label, &dtype).0;
            (
                label.to_owned(),
                doc::column(&column.name),
                is_categorical(&column),
            )
        })
        .collect();
    let literals = [
        ("literal in", word(IN)),
        ("literal out", word(OUT)),
        (
            "literal null",
            literal(json!({ "boolean": null }), Some("String")),
        ),
        ("literal list in", list_of(IN)),
        ("literal list out", list_of(OUT)),
    ];
    held.extend(
        literals
            .into_iter()
            .map(|(label, value)| (label.to_owned(), value, false)),
    );
    held.push((
        "literal Enum".to_owned(),
        literal(json!({ "string": IN }), Some("Enum(categories=['1', '3'])")),
        true,
    ));
    for label in ["Enum", "Enum reversed"] {
        held.push((
            format!("Struct of {label}"),
            struct_of_one(&name_of(label)),
            true,
        ));
    }
    held
}

/// A `Struct` of the one field `x` that holds the column `name`.
fn struct_of_one(name: &str) -> Value {
    doc::expression_from(
        doc::call(
            "polars.struct",
            json!({ "exprs": doc::many(vec![doc::column_then(
                name,
                vec![doc::call("Expr.alias", json!({ "name": doc::string("x") }))],
            )]) }),
        ),
        Vec::new(),
    )
}

/// Each pair of [`sides`] of which one holds categories, as an axis named `name`.
fn side_pairs(name: &'static str) -> Choices<(Value, Value)> {
    let held = sides();
    let mut pairs = Vec::new();
    for (first, one, categorical) in &held {
        for (second, other, other_categorical) in &held {
            if *categorical || *other_categorical {
                pairs.push((
                    format!("{first} and {second}"),
                    (one.clone(), other.clone()),
                ));
            }
        }
    }
    Choices::of(name, pairs)
}

/// The arguments of the function `entry` given `first` and `second`: the first expression
/// parameter and the next one, or both in a parameter that holds several.
fn arguments_of(entry: &'static Entry, first: &Value, second: &Value) -> Result<Value, String> {
    let expressions: Vec<_> = entry
        .parameters()
        .iter()
        .filter(|parameter| matches!(parameter.kind(), Kind::Expression(_)))
        .collect();
    let mut arguments = Map::new();
    let wrapped = |shape: Shape, values: Vec<Value>| match shape {
        Shape::Many => doc::many(values),
        Shape::One | Shape::PerItem(_) => values[0].clone(),
    };
    match expressions.as_slice() {
        [only] => {
            arguments.insert(
                only.name().to_owned(),
                wrapped(only.shape(), vec![first.clone(), second.clone()]),
            );
        }
        [one, two, ..] => {
            arguments.insert(
                one.name().to_owned(),
                wrapped(one.shape(), vec![first.clone()]),
            );
            arguments.insert(
                two.name().to_owned(),
                wrapped(two.shape(), vec![second.clone()]),
            );
        }
        [] => return Err("a function that takes no expression".to_owned()),
    }
    for parameter in entry.parameters() {
        if !arguments.contains_key(parameter.name()) && parameter.is_needed() {
            arguments.insert(
                parameter.name().to_owned(),
                axes::filler(entry, parameter, None)?,
            );
        }
    }
    Ok(Value::Object(arguments))
}

#[derive(Default)]
struct Functions {
    function: Option<&'static Entry>,
    first: Option<Value>,
    second: Option<Value>,
}

#[test]
fn a_function_of_categoricals_enums_and_strings_is_what_polars_says() {
    let functions = axes::entries("function", Applies::Function).keep_unless(|_, entry| {
        (!entry
            .parameters()
            .iter()
            .any(|parameter| matches!(parameter.kind(), Kind::Expression(_))))
        .then(|| "it takes no expression".to_owned())
    });
    Grid::new("categorical-functions")
        .axis(functions, |point: &mut Functions, entry| {
            point.function = Some(*entry);
        })
        .axis(side_pairs("values"), |point, (first, second)| {
            point.first = Some(first.clone());
            point.second = Some(second.clone());
        })
        .judge(|point| {
            let entry = point.function.expect("a function");
            let is_a_struct = |value: &Option<Value>| {
                value
                    .as_ref()
                    .is_some_and(|value| value["expression"]["root"]["entry"] == "polars.struct")
            };
            if entry.id().as_str() == "polars.arctan2"
                && (is_a_struct(&point.first) || is_a_struct(&point.second))
            {
                return Judged::new(Outcome::Unbuildable(ARCTAN2_OF_A_STRUCT.to_owned()));
            }
            let expression = arguments_of(
                entry,
                point.first.as_ref().expect("a first"),
                point.second.as_ref().expect("a second"),
            )
            .map(|arguments| {
                doc::expression_from(doc::call(entry.id().as_str(), arguments), Vec::new())
            });
            question().judge(case(Context::step(Outer::Select), expression))
        })
        .assert_agree(&known_functions(), 1);
}

fn known_functions() -> Vec<Known<Cell>> {
    let walk = |pattern: Pattern, reason, words| {
        Known::new(Cell::WalkRefusesOnly, pattern, reason).saying(words)
    };
    let coalesce = || Pattern::new().is("function", "polars.coalesce");
    vec![
        walk(
            coalesce(),
            ENUM_FILL,
            "rule enum-fill-takes-no-string-literal",
        ),
        walk(
            Pattern::new().one_of("function", ["polars.coalesce", "polars.sum_horizontal"]),
            PLANNED,
            "the schema says Categorical and the rows give String",
        ),
        Known::new(
            Cell::DtypeDiffers,
            coalesce().contains_one_of("values", ["List of Categorical"]),
            "Polars plans a list of `String` for a coalesce of a list of `Categorical` and a list \
             literal and gives the list of `Categorical`, which the walk says: a Polars bug \
             candidate (#292)",
        )
        .saying("the walk gives List(Categorical)"),
        Known::new(
            Cell::Unbuildable,
            Pattern::new()
                .is("function", "polars.arctan2")
                .contains_one_of("values", ["Struct of"]),
            "Polars overflows its stack on `arctan2` of a `Struct`, which ends the process the grid \
             is asked in, so the cell is not asked: the grid of `arctan2` of a struct asks Polars of \
             it in a child process (#292)",
        )
        .saying(ARCTAN2_OF_A_STRUCT),
        Known::new(
            Cell::Unbuildable,
            Pattern::new()
                .one_of(
                    "function",
                    [
                        "polars.date_ranges",
                        "polars.datetime_ranges",
                        "polars.int_ranges",
                    ],
                )
                .contains_one_of("values", ["Struct of"]),
            "the harness reads no size of a range for each row of a `Struct`, so the cell is not \
             asked",
        )
        .saying("refuses no size first"),
        Known::new(
            Cell::PolarsRefusesOnly,
            Pattern::new().is("function", "polars.sum_horizontal").one_of(
                "values",
                [
                    "Struct of Enum and Struct of Enum",
                    "Struct of Enum reversed and Struct of Enum reversed",
                ],
            ),
            "Polars adds two `Struct`s field by field and adds no `Enum`, where the walk judges \
             no field of a sum (#384)",
        )
        .saying("`add` operation not supported"),
    ]
}

/// What reads the values a call gives: nothing, a comparison with a literal outside the
/// categories, a comparison with a column of other categories, the physical values, and a
/// string method.
fn reads() -> Choices<Option<(&'static str, Value)>> {
    let other = doc::column(&name_of("Enum reversed"));
    Choices::of(
        "read by",
        [
            ("nothing", None),
            (
                "below a literal out",
                Some(("Expr.lt", json!({ "other": word(OUT) }))),
            ),
            (
                "equal to another Enum",
                Some(("Expr.eq", json!({ "other": other }))),
            ),
            ("to_physical", Some(("Expr.to_physical", json!({})))),
            ("str.len_bytes", Some(("Expr.str.len_bytes", json!({})))),
        ],
    )
}

fn read(expression: Value, by: &Option<(&'static str, Value)>) -> Value {
    match by {
        Some((entry, arguments)) => followed(expression, entry, arguments.clone()),
        None => expression,
    }
}

fn condition(first: &Value, second: &Value) -> Value {
    doc::expression_from(
        doc::call(
            "polars.when",
            json!({ "predicates": doc::many(vec![doc::column("f")]) }),
        ),
        vec![
            doc::call("When.then", json!({ "statement": first })),
            doc::call("Then.otherwise", json!({ "statement": second })),
        ],
    )
}

/// The form of a condition of two values and how it is read.
type Formed = (&'static str, Option<(&'static str, Value)>);

/// The forms of a condition: of the two values with `otherwise`, followed by each of [`reads`]; of
/// the first alone without it, and a chain of the two without it, which no method follows, each as
/// it is and given to a comparison of another `Enum`.
fn condition_forms() -> Choices<Formed> {
    let mut held: Vec<(String, Formed)> = reads()
        .iter()
        .map(|(label, by)| {
            (
                format!("with otherwise, {label}"),
                ("otherwise", by.clone()),
            )
        })
        .collect();
    let compared: Option<(&'static str, Value)> =
        Some(("given to eq of another Enum", Value::Null));
    for (form, said) in [
        ("open", "without otherwise"),
        ("chain", "a chain without otherwise"),
    ] {
        held.push((format!("{said}, nothing"), (form, None)));
        held.push((
            format!("{said}, given to eq of another Enum"),
            (form, compared.clone()),
        ));
    }
    Choices::of("form and read", held)
}

fn condition_of(
    form: &str,
    by: &Option<(&'static str, Value)>,
    first: &Value,
    second: &Value,
) -> Value {
    if form == "otherwise" {
        return read(condition(first, second), by);
    }
    let predicates = |name: &str| json!({ "predicates": doc::many(vec![doc::column(name)]) });
    let mut calls = vec![doc::call("When.then", json!({ "statement": first }))];
    if form == "chain" {
        calls.push(doc::call("Then.when", predicates("f")));
        calls.push(doc::call(
            "ChainedWhen.then",
            json!({ "statement": second }),
        ));
    }
    let made = doc::expression_from(doc::call("polars.when", predicates("f")), calls);
    match by {
        Some(_) => followed(
            doc::column(&name_of("Enum reversed")),
            "Expr.eq",
            json!({ "other": made }),
        ),
        None => made,
    }
}

#[derive(Default)]
struct Conditions {
    form: Option<Formed>,
    first: Option<Value>,
    second: Option<Value>,
    context: Option<Context>,
}

#[test]
fn a_condition_of_categoricals_enums_and_strings_is_what_polars_says() {
    Grid::new("categorical-conditions")
        .axis(
            side_pairs("then and otherwise"),
            |point: &mut Conditions, (first, second)| {
                point.first = Some(first.clone());
                point.second = Some(second.clone());
            },
        )
        .axis(condition_forms(), |point, form| {
            point.form = Some(form.clone())
        })
        .axis(places(), |point, context| point.context = Some(*context))
        .judge(|point| {
            let (form, by) = point.form.as_ref().expect("a form");
            let expression = condition_of(
                form,
                by,
                point.first.as_ref().expect("a first"),
                point.second.as_ref().expect("a second"),
            );
            question().judge(case(point.context.expect("a context"), Ok(expression)))
        })
        .assert_agree(&known_conditions(), 1);
}

fn known_conditions() -> Vec<Known<Cell>> {
    vec![
        Known::new(
            Cell::CannotTellPolarsAllows,
            Pattern::new().contains_one_of(
                "then and otherwise",
                ["Array of", "List of", "Struct of", "literal list"],
            ),
            "the walk knows no supertype of two values of other classes, such as an `Array` and a \
             `List`, or a `Struct` or a list and a `String`, a literal or a categorical value, so \
             it tells no dtype of the condition and judges no call after it, which Polars takes \
             (#686)",
        )
        .saying("is not known"),
    ]
}

#[derive(Default)]
struct Carried {
    column: Option<Column>,
    method: Option<&'static Entry>,
    read: Option<Option<(&'static str, Value)>>,
}

/// The arguments a method is given where the grid reads what it gives: each needed parameter given
/// what [`axes::filler`] gives it, a `by` the helper integers, a count of 1, `reshape` one
/// dimension of every value, a `dtype` the column's own where a document writes it and `String`
/// where it does not, and `over` a partition of the helper integers.
fn needed_arguments(entry: &'static Entry, column: &Column) -> Result<Value, String> {
    let mut arguments = Map::new();
    for parameter in entry.parameters() {
        if !parameter.is_needed() {
            continue;
        }
        let value = if matches!(parameter.name(), "by" | "more_by") {
            match parameter.shape() {
                Shape::Many => doc::many(vec![doc::column("n")]),
                Shape::One | Shape::PerItem(_) => doc::column("n"),
            }
        } else if parameter.name() == "n" && matches!(parameter.kind(), Kind::Expression(_)) {
            doc::integer_literal(1)
        } else if parameter.name() == "dimensions" {
            doc::many(vec![doc::integer(-1)])
        } else if parameter.kind() == Kind::Dtype {
            match axes::filler(entry, parameter, Some(column)) {
                Ok(dtype) => dtype,
                Err(_) => axes::filler(entry, parameter, Some(&as_strings(column)))?,
            }
        } else {
            axes::filler(entry, parameter, Some(&as_strings(column)))?
        };
        arguments.insert(parameter.name().to_owned(), value);
    }
    if entry.id().as_str() == "Expr.over" {
        arguments.insert("partition_by".to_owned(), doc::many(vec![doc::column("n")]));
    }
    Ok(Value::Object(arguments))
}

#[test]
fn the_categories_a_call_gives_are_what_polars_says() {
    let methods = axes::entries("method", Applies::Expression).keep_unless(|_, entry| {
        needed_arguments(entry, &made("Enum", &enumeration(&["1", "3"])).0)
            .err()
            .map(|why| format!("a needed argument of it is one no grid gives: {why}"))
    });
    Grid::new("categorical-carried")
        .axis(columns("column"), |point: &mut Carried, column| {
            point.column = Some(column.clone());
        })
        .axis(methods, |point, entry| point.method = Some(*entry))
        .axis(reads(), |point, by| point.read = Some(by.clone()))
        .judge(|point| {
            let column = point.column.as_ref().expect("a column");
            let entry = point.method.expect("a method");
            let built = needed_arguments(entry, column).and_then(|arguments| {
                let expression = read(
                    doc::column_then(
                        &column.name,
                        vec![doc::call(entry.id().as_str(), arguments)],
                    ),
                    point.read.as_ref().expect("a read"),
                );
                case(Context::step(Outer::Select), Ok(expression))
            });
            question().judge(built)
        })
        .assert_agree(&known_carried(), 1);
}

fn known_carried() -> Vec<Known<Cell>> {
    let walk = |pattern: Pattern, reason, words| {
        Known::new(Cell::WalkRefusesOnly, pattern, reason).saying(words)
    };
    let method = |label: &'static str| Pattern::new().is("method", label);
    let nested = [
        "List of Categorical",
        "List of Enum",
        "Array of Categorical",
        "Array of Enum",
    ];
    let arrays = ["Array of Categorical", "Array of Enum"];
    vec![
        Known::new(
            Cell::CannotTellPolarsAllows,
            Pattern::new()
                .one_of("column", nested)
                .is("method", "Expr.rolling")
                .is("read by", "to_physical"),
            "`rolling` gathers a list or an array of categories into a list of lists or of \
             arrays, which has no class, so the walk cannot tell what `to_physical` gives of it \
             (#237)",
        )
        .saying("is not known"),
        walk(
            Pattern::new()
                .one_of(
                    "column",
                    [
                        "List of Categorical",
                        "List of Enum",
                        "Array of Categorical",
                        "Array of Enum",
                    ],
                )
                .is("method", "Expr.to_physical")
                .is("read by", "to_physical"),
            "the tables hold no lines of a list or an array of the unsigned codes of the column, \
             of which `to_physical` is not judged (#621)",
            "rule element-dtype-is-measured",
        ),
        walk(
            Pattern::new()
                .one_of("column", arrays)
                .is("method", "Expr.reverse"),
            "Polars panics where it reverses an `Array` of `Categorical` or of `Enum` values in \
             the in-memory engine, and in the streaming engine with 1 or 2 threads; with 3 or more \
             the streaming engine reverses it, which the rule refuses (#292)",
            "rule element-dtype-is-implemented",
        )
        .shared(),
        walk(
            Pattern::new()
                .one_of("column", ["Enum", "Enum reversed"])
                .is("method", "Expr.fill_null"),
            ENUM_FILL,
            "rule enum-fill-takes-no-string-literal",
        ),
        walk(method("Expr.is_in"), IS_IN, "rule is-in-takes-a-list"),
        walk(
            Pattern::new()
                .is("column", "Enum reversed")
                .is("read by", "equal to another Enum"),
            "the call gives as many values as the rows by chance, where the walk says that it \
             may give another count (#232)",
            "rule values-meet-in-count",
        ),
        walk(
            method("Expr.sample").is("read by", "below a literal out"),
            "whether the sample holds the null row, which Polars casts to no dtype, is by chance",
            "cannot cast",
        )
        .shared(),
        walk(
            method("Expr.sample").is("read by", "below a literal out"),
            "whether the sample holds the null row, which Polars compares with no literal, is by \
             chance",
            "rule enum-literal-is-a-category",
        )
        .shared(),
        walk(
            Pattern::new()
                .one_of("method", ["Expr.min_by", "Expr.max_by"])
                .is("read by", "below a literal out"),
            "which of the rows of an equal key is taken, the null row among them, is by chance",
            "cannot cast",
        )
        .shared(),
        walk(
            Pattern::new()
                .one_of("method", ["Expr.min_by", "Expr.max_by"])
                .is("read by", "below a literal out"),
            "which of the rows of an equal key is taken, the null row among them, is by chance",
            "rule enum-literal-is-a-category",
        )
        .shared(),
        walk(
            Pattern::new().one_of("column", nested),
            PLANNED,
            "the rows give Float",
        ),
        Known::new(
            Cell::CannotTellPolarsAllows,
            Pattern::new()
                .one_of("method", ["Expr.implode", "Expr.repeat_by"])
                .is("read by", "to_physical")
                .one_of("column", nested),
            "the values of a list or an array in one list, or repeated, are a list of lists or of \
             arrays, which has no class (#237)",
        )
        .saying("is not known"),
        Known::new(
            Cell::PolarsRefusesOnly,
            method("Expr.replace_strict"),
            "`old` and `new` are the one string `\"1\"` and there is no `default`, so Polars \
             refuses the other values at execution, which the data decide",
        )
        .saying("incomplete mapping"),
        Known::new(
            Cell::PolarsRefusesOnly,
            method("Expr.list.to_array").one_of("column", ["List of Categorical", "List of Enum"]),
            "the lists of the column hold one value or two, which Polars refuses as an `Array` of \
             one, as the data decide",
        )
        .saying("not all elements have the specified width"),
        Known::new(
            Cell::PolarsRefusesOnly,
            Pattern::new().one_of("method", ["Expr.item", "Expr.list.item"]),
            "`item` takes one value, and the column holds as many as the rows, which the walk does \
             not know",
        )
        .saying("expected a single value"),
        Known::new(
            Cell::PolarsRefusesOnly,
            method("Expr.drop_nulls").is("read by", "equal to another Enum"),
            "the column holds a null, without which it is shorter than the other column, which \
             the walk does not know",
        )
        .saying("zip node received non-equal length inputs"),
        Known::new(
            Cell::WalkRefusesOnly,
            method("Expr.interpolate")
                .one_of("column", arrays)
                .is("read by", "to_physical"),
            "the walk refuses a linear `interpolate` of an `Array` of `Categorical` or of `Enum` \
             values: Polars gives their codes under the dtype of its schema, which a call that \
             reads the codes takes, such as `to_physical` in its in-memory engine (#846)",
        )
        .saying("rule array-interpolate-keeps-its-dtype"),
    ]
}

/// The columns a `Struct` or a call of three values is made of: the scalar ones, by label.
const SCALARS: [&str; 5] = [
    "Categorical",
    "Categorical named",
    "Enum",
    "Enum reversed",
    "String",
];

fn field(name: &str) -> Value {
    doc::call("Expr.struct.field", json!({ "name": { "field": name } }))
}

/// A field read of what makes a `Struct` of categorical values: a `Struct` of two columns, the
/// values that `value_counts` and `rle` count, the fields that `to_struct` makes of a list and an
/// array, and the categories that `hist` gives.
fn fields_read() -> Choices<Value> {
    let struct_of = |first: &str, second: &str| {
        doc::expression_from(
            doc::call(
                "polars.struct",
                json!({ "exprs": doc::many(vec![
                    doc::column(&name_of(first)),
                    doc::column(&name_of(second)),
                ]) }),
            ),
            Vec::new(),
        )
    };
    let mut held: Vec<(String, Value)> = Vec::new();
    for first in SCALARS {
        for second in SCALARS {
            if first == second || (first == "String" || second == "String") && first != "Enum" {
                continue;
            }
            let pair = format!("struct of {first} and {second}");
            let made = struct_of(first, second);
            held.push((
                format!("{pair}, the first field"),
                doc::then(made.clone(), [field(&name_of(first))]),
            ));
            held.push((
                format!("{pair}, the second field"),
                doc::then(made.clone(), [field(&name_of(second))]),
            ));
            held.push((
                format!("{pair}, the second field by index"),
                doc::then(
                    made.clone(),
                    [doc::call(
                        "Expr.struct.__getitem__",
                        json!({ "item": doc::integer(1) }),
                    )],
                ),
            ));
            held.push((
                format!("{pair}, the second field of the first value"),
                doc::then(
                    made.clone(),
                    [doc::call("Expr.first", json!({})), field(&name_of(second))],
                ),
            ));
            held.push((
                format!("{pair}, the physical second field"),
                doc::then(
                    made,
                    [
                        doc::call("Expr.to_physical", json!({})),
                        field(&name_of(second)),
                    ],
                ),
            ));
        }
    }
    for (label, dtype) in dtypes() {
        if label == "String" {
            continue;
        }
        let name = name_of(label);
        let column = doc::column(&name);
        held.push((
            format!("{label}, the values value_counts counts"),
            doc::then(
                column.clone(),
                [doc::call("Expr.value_counts", json!({})), field(&name)],
            ),
        ));
        held.push((
            format!("{label}, the values of rle"),
            doc::then(
                column.clone(),
                [doc::call("Expr.rle", json!({})), field("value")],
            ),
        ));
        let names = doc::many(vec![doc::string("p"), doc::string("q")]);
        match dtype {
            DataType::List(_) => held.push((
                format!("{label}, a field of list.to_struct"),
                doc::then(
                    column,
                    [
                        doc::call("Expr.list.to_struct", json!({ "fields": names })),
                        field("p"),
                    ],
                ),
            )),
            DataType::Array(..) => held.push((
                format!("{label}, a field of arr.to_struct"),
                doc::then(
                    column,
                    [doc::call("Expr.arr.to_struct", json!({})), field("field_0")],
                ),
            )),
            _ => {}
        }
    }
    let hist = |breakpoint: bool| {
        doc::call(
            "Expr.hist",
            json!({
                "include_category": doc::boolean(true),
                "include_breakpoint": doc::boolean(breakpoint),
            }),
        )
    };
    for breakpoint in [false, true] {
        held.push((
            format!("hist, the categories, with breakpoints {breakpoint}"),
            doc::then(doc::column("n"), [hist(breakpoint), field("category")]),
        ));
        held.push((
            format!("hist in JSON, with breakpoints {breakpoint}"),
            doc::then(
                doc::column("n"),
                [
                    hist(breakpoint),
                    doc::call("Expr.struct.json_encode", json!({})),
                ],
            ),
        ));
    }
    // What gives the categories of its values: a repeat, a JSON value, and the value given to a
    // method that follows a null, which holds none.
    for (label, dtype) in [("Enum reversed", REVERSED), ("Categorical", "Categorical")] {
        let value = doc::column_then(&name_of(label), vec![doc::call("Expr.first", json!({}))]);
        held.push((
            format!("repeat of the first {label}"),
            doc::expression_from(
                doc::call(
                    "polars.repeat",
                    json!({ "value": value, "n": doc::integer_literal(3) }),
                ),
                Vec::new(),
            ),
        ));
        held.push((
            format!("a JSON string as {label}"),
            followed(
                literal(json!({ "string": "\"1\"" }), None),
                "Expr.str.json_decode",
                json!({ "dtype": doc::dtype(dtype) }),
            ),
        ));
        let null = || literal(json!({ "boolean": null }), None);
        let column = || doc::column(&name_of(label));
        for (method, arguments) in [
            ("Expr.fill_null", json!({ "value": column() })),
            ("Expr.fill_nan", json!({ "value": column() })),
            ("Expr.shift", json!({ "fill_value": value.clone() })),
            ("Expr.append", json!({ "other": column() })),
        ] {
            held.push((
                format!("{method} of a null given {label}"),
                followed(null(), method, arguments),
            ));
        }
        held.push((
            format!("Expr.list.concat of a null list given {label}"),
            followed(
                literal(json!({ "list": [{ "boolean": null }] }), None),
                "Expr.list.concat",
                json!({ "other": doc::many(vec![column()]) }),
            ),
        ));
    }
    Choices::of("made", held)
}

#[derive(Default)]
struct Fields {
    made: Option<Value>,
    read: Option<Option<(&'static str, Value)>>,
    context: Option<Context>,
}

#[test]
fn the_categories_of_the_fields_a_call_makes_are_what_polars_says() {
    Grid::new("categorical-fields")
        .axis(fields_read(), |point: &mut Fields, made| {
            point.made = Some(made.clone());
        })
        .axis(reads(), |point, by| point.read = Some(by.clone()))
        .axis(places(), |point, context| point.context = Some(*context))
        .judge(|point| {
            let expression = read(
                point.made.clone().expect("made"),
                point.read.as_ref().expect("a read"),
            );
            question().judge(case(point.context.expect("a context"), Ok(expression)))
        })
        .assert_agree(&known_fields(), 1);
}

fn known_fields() -> Vec<Known<Cell>> {
    vec![
        Known::new(
            Cell::WalkRefusesOnly,
            Pattern::new()
                .contains_one_of(
                    "made",
                    [
                        "Enum reversed, the values",
                        "repeat of the first Enum reversed",
                    ],
                )
                .is("read by", "equal to another Enum"),
            "the values counted or repeated are as many as the rows of the other column by chance, \
             where the walk says that they may be another count (#232)",
        )
        .saying("rule values-meet-in-count"),
    ]
}

/// Whether Polars or the walk is asked of three values of which one holds categories: each value a
/// function of three expressions is given.
fn three_values() -> Vec<(&'static str, Value, bool)> {
    let column = |label: &str| doc::column(&name_of(label));
    vec![
        ("Enum", column("Enum"), true),
        ("Enum reversed", column("Enum reversed"), true),
        ("Categorical", column("Categorical"), true),
        ("String", column("String"), false),
        ("literal in", word(IN), false),
        ("literal out", word(OUT), false),
        (
            "literal null",
            literal(json!({ "boolean": null }), Some("String")),
            false,
        ),
        ("List of Enum", column("List of Enum"), true),
        ("literal list in", list_of(IN), false),
    ]
}

/// Each three of [`three_values`] of which one holds categories, as an axis named `name`.
fn triples(name: &'static str) -> Choices<[Value; 3]> {
    let held = three_values();
    let mut triples = Vec::new();
    for (first, one, a) in &held {
        for (second, two, b) in &held {
            for (third, three, c) in &held {
                if *a || *b || *c {
                    triples.push((
                        format!("{first}, {second}, {third}"),
                        [one.clone(), two.clone(), three.clone()],
                    ));
                }
            }
        }
    }
    Choices::of(name, triples)
}

/// The functions that put all their expressions in one dtype.
fn combining(name: &'static str) -> Choices<&'static Entry> {
    axes::entries(name, Applies::Function).keep_unless(|_, entry| {
        (!matches!(
            entry.id().as_str(),
            "polars.coalesce"
                | "polars.concat_arr"
                | "polars.concat_list"
                | "polars.list"
                | "polars.max_horizontal"
                | "polars.min_horizontal"
        ))
        .then(|| "it puts no values of a categorical dtype in one dtype".to_owned())
    })
}

/// The arguments of the function `entry` given three values: the first in `exprs` and the others
/// in `more_exprs`, or all three in `exprs` where it takes one parameter.
fn arguments_of_three(entry: &Entry, values: [Value; 3]) -> Value {
    let [first, second, third] = values;
    if entry
        .parameters()
        .iter()
        .any(|parameter| parameter.name() == "more_exprs")
    {
        json!({ "exprs": first, "more_exprs": doc::many(vec![second, third]) })
    } else {
        json!({ "exprs": doc::many(vec![first, second, third]) })
    }
}

#[derive(Default)]
struct Three {
    function: Option<&'static Entry>,
    values: Option<[Value; 3]>,
}

#[test]
fn a_function_of_three_values_is_what_polars_says() {
    Grid::new("categorical-three")
        .axis(combining("function"), |point: &mut Three, entry| {
            point.function = Some(*entry);
        })
        .axis(triples("values"), |point, values| {
            point.values = Some(values.clone());
        })
        .judge(|point| {
            let entry = point.function.expect("a function");
            let arguments = arguments_of_three(entry, point.values.clone().expect("values"));
            let expression =
                doc::expression_from(doc::call(entry.id().as_str(), arguments), Vec::new());
            question().judge(case(Context::step(Outer::Select), Ok(expression)))
        })
        .assert_agree(&known_three(), 1);
}

fn known_three() -> Vec<Known<Cell>> {
    vec![
        Known::new(
            Cell::CannotTellPolarsAllows,
            Pattern::new().one_of(
                "function",
                ["polars.coalesce", "polars.concat_list", "polars.list"],
            ),
            "the walk tells no supertype of three expressions or more of different dtypes (#384)",
        )
        .saying("the supertype of three or more expressions of different dtypes is not known"),
    ]
}

/// A call with one Boolean or choice option set, or none.
type Optioned = (&'static Entry, Option<(&'static str, Value)>);

/// Every call of an expression or of a function that takes an expression, and that has a Boolean or
/// a choice option, with each value of each, one at a time, and with none. `week_mask` is no
/// Boolean of the call, and `with_replacement` draws more than the harness asks Polars of.
fn optioned(name: &'static str) -> Choices<Optioned> {
    let mut held: Vec<(String, Optioned)> = Vec::new();
    for entry in dageist_catalog::entries().iter().filter(|entry| {
        matches!(entry.applies(), Applies::Expression | Applies::Function)
            && entry
                .parameters()
                .iter()
                .any(|parameter| matches!(parameter.kind(), Kind::Expression(_)))
    }) {
        let mut options: Vec<(&'static str, String, Value)> = Vec::new();
        for parameter in entry.parameters() {
            match parameter.kind() {
                // A `week_mask` is a list of Booleans, and a sample with replacement is past the
                // bound that the harness asks Polars of.
                _ if matches!(parameter.name(), "week_mask" | "with_replacement") => {}
                Kind::Boolean => {
                    for set in [true, false] {
                        options.push((parameter.name(), set.to_string(), doc::boolean(set)));
                    }
                }
                Kind::Choice(words) => {
                    for word in words {
                        options.push((parameter.name(), (*word).to_owned(), doc::choice(word)));
                    }
                }
                _ => {}
            }
        }
        if options.is_empty() {
            continue;
        }
        held.push((
            format!("{}, the defaults", entry.id().as_str()),
            (entry, None),
        ));
        for (parameter, label, value) in options {
            held.push((
                format!("{}, {parameter}={label}", entry.id().as_str()),
                (entry, Some((parameter, value))),
            ));
        }
    }
    Choices::of(name, held)
}

/// Two columns: of other categories and of the same.
fn option_pairs() -> Choices<(&'static str, &'static str)> {
    Choices::of(
        "columns",
        [
            ("Enum", "Enum reversed"),
            ("Categorical", "Categorical named"),
            ("Enum", "Categorical"),
            ("Enum", "Enum"),
            ("Categorical", "Categorical"),
        ]
        .map(|(one, two)| (format!("{one} beside {two}"), (one, two))),
    )
}

/// The arguments of `entry` given the column `other`, or the two columns where it is a function.
fn optioned_arguments(entry: &'static Entry, one: &str, other: &str) -> Result<Value, String> {
    let (one, other) = (doc::column(&name_of(one)), doc::column(&name_of(other)));
    if entry.applies() == Applies::Function {
        return arguments_of(entry, &one, &other);
    }
    let mut arguments = Map::new();
    for parameter in entry.parameters() {
        if matches!(parameter.kind(), Kind::Expression(_)) && !parameter.role().is_a_count() {
            let given = match parameter.shape() {
                Shape::Many => doc::many(vec![other.clone()]),
                Shape::One | Shape::PerItem(_) => other.clone(),
            };
            arguments.insert(parameter.name().to_owned(), given);
        } else if parameter.is_needed() {
            arguments.insert(
                parameter.name().to_owned(),
                axes::filler(entry, parameter, None)?,
            );
        }
    }
    Ok(Value::Object(arguments))
}

#[derive(Default)]
struct Options {
    call: Option<Optioned>,
    columns: Option<(&'static str, &'static str)>,
}

#[test]
fn each_option_of_a_call_of_two_values_is_what_polars_says() {
    Grid::new("categorical-options")
        .axis(optioned("call"), |point: &mut Options, call| {
            point.call = Some(call.clone());
        })
        .axis(option_pairs(), |point, columns| {
            point.columns = Some(*columns)
        })
        .judge(|point| {
            let (entry, option) = point.call.clone().expect("a call");
            let (one, other) = point.columns.expect("columns");
            let built = optioned_arguments(entry, one, other).and_then(|mut arguments| {
                if let Some((parameter, value)) = option {
                    arguments[parameter] = value;
                }
                let call = doc::call(entry.id().as_str(), arguments);
                let expression = if entry.applies() == Applies::Function {
                    doc::expression_from(call, Vec::new())
                } else {
                    doc::column_then(&name_of(one), vec![call])
                };
                case(Context::step(Outer::Select), Ok(expression))
            });
            question().judge(built)
        })
        .assert_agree(&known_options(), 1);
}

fn known_options() -> Vec<Known<Cell>> {
    vec![
        Known::new(
            Cell::WalkRefusesOnly,
            Pattern::new()
                .contains_one_of("call", ["Expr.is_in"])
                .one_of(
                    "columns",
                    ["Enum beside Enum", "Categorical beside Categorical"],
                ),
            IS_IN,
        )
        .saying("rule is-in-takes-a-list"),
    ]
}

/// The `Enum` of the categories `"3"` and `"1"`, as a document writes it.
const REVERSED: &str = "Enum(categories=['3', '1'])";
/// The `Enum` of the categories `"1"` and `"3"`, as a document writes it.
const ORDERED: &str = "Enum(categories=['1', '3'])";

#[derive(Default)]
struct Replaced {
    column: Option<&'static str>,
    new: Option<Value>,
    default: Option<Option<Value>>,
    dtype: Option<Option<&'static str>>,
}

#[test]
fn a_strict_replacement_with_each_return_dtype_is_what_polars_says() {
    let first =
        |label: &str| doc::column_then(&name_of(label), vec![doc::call("Expr.first", json!({}))]);
    let new = Choices::of(
        "new",
        [
            ("a literal in", word(IN)),
            ("a literal out", word(OUT)),
            (
                "a null literal",
                literal(json!({ "boolean": null }), Some("String")),
            ),
            ("the first Enum", first("Enum")),
            ("the first Enum reversed", first("Enum reversed")),
            ("the first Categorical", first("Categorical")),
            ("the first String", first("String")),
        ],
    );
    let default = Choices::of(
        "default",
        [
            ("none", None),
            ("a literal in", Some(word(IN))),
            ("a literal out", Some(word(OUT))),
            ("an Enum", Some(doc::column(&name_of("Enum")))),
            (
                "an Enum reversed",
                Some(doc::column(&name_of("Enum reversed"))),
            ),
        ],
    );
    let dtype = Choices::of(
        "return_dtype",
        [
            ("none", None),
            ("String", Some("String")),
            ("Categorical", Some("Categorical")),
            ("Enum", Some(ORDERED)),
            ("Enum reversed", Some(REVERSED)),
        ],
    );
    let columns = Choices::of(
        "column",
        SCALARS
            .map(|label| (label, label))
            .into_iter()
            .chain([("integers", "integers")]),
    );
    Grid::new("categorical-replaced")
        .axis(columns, |point: &mut Replaced, column| {
            point.column = Some(*column);
        })
        .axis(new, |point, value| point.new = Some(value.clone()))
        .axis(default, |point, value| point.default = Some(value.clone()))
        .axis(dtype, |point, value| point.dtype = Some(*value))
        .judge(|point| {
            let label = point.column.expect("a column");
            let (name, old) = if label == "integers" {
                ("n".to_owned(), doc::integer_literal(1))
            } else {
                (name_of(label), first(label))
            };
            let mut arguments = json!({
                "old": old,
                "new": point.new.clone().expect("new"),
            });
            if let Some(value) = point.default.clone().expect("a default") {
                arguments["default"] = value;
            }
            if let Some(word) = point.dtype.expect("a dtype") {
                arguments["return_dtype"] = doc::dtype(word);
            }
            let expression =
                doc::column_then(&name, vec![doc::call("Expr.replace_strict", arguments)]);
            question().judge(case(Context::step(Outer::Select), Ok(expression)))
        })
        .assert_agree(&known_replaced(), 1);
}

fn known_replaced() -> Vec<Known<Cell>> {
    vec![
        Known::new(
            Cell::CannotTellPolarsAllows,
            Pattern::new().one_of(
                "default",
                [
                    "a literal in",
                    "a literal out",
                    "an Enum",
                    "an Enum reversed",
                ],
            ),
            "the tables measured `new` and `default` of one dtype, so the walk tells no \
             replacement of two classes, also where a `return_dtype` casts both (#686)",
        )
        .saying("the dtype of an argument of `Expr.replace_strict` is not known"),
        Known::new(
            Cell::WalkRefusesOnly,
            Pattern::new().one_of("return_dtype", ["Enum", "Enum reversed"]),
            NO_CATEGORY,
        )
        .saying("rule enum-literal-is-a-category"),
        Known::new(
            Cell::PolarsRefusesOnly,
            Pattern::new().is("default", "none"),
            "`old` is one value and there is no `default`, so Polars refuses the other values at \
             execution, which the data decide",
        )
        .saying("incomplete mapping"),
    ]
}

#[derive(Default)]
struct Cast {
    literal: Option<Value>,
    dtype: Option<&'static str>,
    strict: Option<Option<bool>>,
}

#[test]
fn a_string_literal_cast_to_a_dtype_of_categories_is_what_polars_says() {
    let dtypes = Choices::of(
        "dtype",
        [
            "Categorical",
            ORDERED,
            "String",
            "List(Categorical)",
            "List(Enum(categories=['1', '3']))",
        ]
        .map(|word| (word, word)),
    );
    let strict = Choices::of("strict", [("omitted", None), ("false", Some(false))]);
    Grid::new("categorical-casts")
        .axis(
            literals().with(
                "a number cast to String",
                followed(
                    literal(json!({ "integer": 5 }), None),
                    "Expr.cast",
                    json!({ "dtype": doc::dtype("String") }),
                ),
            ),
            |point: &mut Cast, literal| {
                point.literal = Some(literal.clone());
            },
        )
        .axis(dtypes, |point, dtype| point.dtype = Some(*dtype))
        .axis(strict, |point, strict| point.strict = Some(*strict))
        .judge(|point| {
            let mut arguments = json!({ "dtype": doc::dtype(point.dtype.expect("a dtype")) });
            if let Some(strict) = point.strict.expect("strict") {
                arguments["strict"] = doc::boolean(strict);
            }
            let expression = followed(
                point.literal.clone().expect("a literal"),
                "Expr.cast",
                arguments,
            );
            question().judge(case(Context::step(Outer::Select), Ok(expression)))
        })
        .assert_agree(&known_casts(), 1);
}

fn known_casts() -> Vec<Known<Cell>> {
    vec![
        Known::new(
            Cell::WalkRefusesOnly,
            Pattern::new().is("literal", "null given String").one_of(
                "dtype",
                ["List(Categorical)", "List(Enum(categories=['1', '3']))"],
            ),
            "the tables read a null literal given `String` as a `String` column, which Polars \
             casts to no list (#228)",
        )
        .saying("casting from"),
        Known::new(
            Cell::PolarsRefusesOnly,
            Pattern::new()
                .is("literal", "first of out")
                .is("dtype", ORDERED),
            "the first value of a literal is no literal that the walk reads, and Polars casts it \
             to the `Enum` and refuses a value that is no category (#258)",
        )
        .saying("conversion from `str` to `enum` failed"),
        Known::new(
            Cell::PolarsRefusesOnly,
            Pattern::new()
                .is("literal", "a number cast to String")
                .is("dtype", ORDERED)
                .is("strict", "omitted"),
            "a number cast to `String` is no string literal that the walk reads, and Polars casts \
             it to the `Enum` and refuses a string that is no category (#258)",
        )
        .saying("conversion from `str` to `enum` failed"),
    ]
}

/// The calls that the three rules of the categories decide, each branch of each rule, as an axis
/// named `name`: values of other categories, a string literal that is no category and a string
/// literal that fills an `Enum`.
fn decided(name: &'static str) -> Choices<Value> {
    let column = |label: &str| doc::column(&name_of(label));
    let first =
        |label: &str| doc::column_then(&name_of(label), vec![doc::call("Expr.first", json!({}))]);
    let after =
        |label: &str, entry: &str, arguments: Value| followed(column(label), entry, arguments);
    let function = |entry: &str, arguments: Value| {
        doc::expression_from(doc::call(entry, arguments), Vec::new())
    };
    let two = |entry: &str, one: Value, other: Value| {
        function(
            entry,
            json!({ "exprs": one, "more_exprs": doc::many(vec![other]) }),
        )
    };
    let other = |value: Value| json!({ "other": value });
    let replaced = |label: &str, new: Value, default: Value, dtype: Option<&str>| {
        let mut arguments = json!({ "old": first(label), "new": new, "default": default });
        if let Some(dtype) = dtype {
            arguments["return_dtype"] = doc::dtype(dtype);
        }
        after(label, "Expr.replace_strict", arguments)
    };
    let list_word = |value: &str| list_of(value);
    Choices::of(
        name,
        [
            // Values of other categories.
            (
                "coalesce of other Enums",
                two("polars.coalesce", column("Enum"), column("Enum reversed")),
            ),
            (
                "concat_list of other Categoricals",
                two(
                    "polars.concat_list",
                    column("Categorical"),
                    column("Categorical named"),
                ),
            ),
            (
                "max_horizontal of an Enum and a Categorical",
                function(
                    "polars.max_horizontal",
                    json!({ "exprs": doc::many(vec![column("Enum"), column("Categorical")]) }),
                ),
            ),
            (
                "eq of other Enums",
                after("Enum", "Expr.eq", other(column("Enum reversed"))),
            ),
            (
                "lt of other Categoricals",
                after("Categorical", "Expr.lt", other(column("Categorical named"))),
            ),
            (
                "is_between bounds of another Enum",
                after(
                    "Enum",
                    "Expr.is_between",
                    json!({
                        "lower_bound": column("Enum reversed"),
                        "upper_bound": column("Enum reversed"),
                    }),
                ),
            ),
            (
                "is_in a list of another Enum",
                after(
                    "Enum",
                    "Expr.is_in",
                    other(doc::column_then(
                        &name_of("Enum reversed"),
                        vec![doc::call("Expr.implode", json!({}))],
                    )),
                ),
            ),
            (
                "fill_null with another Enum",
                after(
                    "Enum",
                    "Expr.fill_null",
                    json!({ "value": column("Enum reversed") }),
                ),
            ),
            (
                "shift filled with another Enum",
                after(
                    "Enum",
                    "Expr.shift",
                    json!({
                        "n": doc::integer_literal(1),
                        "fill_value": first("Enum reversed"),
                    }),
                ),
            ),
            (
                "append of another Enum",
                after("Enum", "Expr.append", other(column("Enum reversed"))),
            ),
            (
                "a strict replacement of other Enums",
                replaced("Enum", first("Enum reversed"), column("Enum"), None),
            ),
            (
                "a condition of other Enums",
                condition(&column("Enum"), &column("Enum reversed")),
            ),
            (
                "corr spearman of other Enums",
                function(
                    "polars.corr",
                    json!({
                        "a": column("Enum"),
                        "b": column("Enum reversed"),
                        "method": doc::choice("spearman"),
                    }),
                ),
            ),
            (
                "eq of Structs of other Enums",
                followed(
                    struct_of_one(&name_of("Enum")),
                    "Expr.eq",
                    other(struct_of_one(&name_of("Enum reversed"))),
                ),
            ),
            (
                "coalesce of Structs of other Enums",
                two(
                    "polars.coalesce",
                    struct_of_one(&name_of("Enum")),
                    struct_of_one(&name_of("Enum reversed")),
                ),
            ),
            // A string literal that is no category.
            (
                "lt a literal out",
                after("Enum", "Expr.lt", other(word(OUT))),
            ),
            (
                "is_between a literal out",
                after(
                    "Enum",
                    "Expr.is_between",
                    json!({ "lower_bound": word(IN), "upper_bound": word(OUT) }),
                ),
            ),
            (
                "replace a literal out",
                after(
                    "Enum",
                    "Expr.replace",
                    json!({ "old": word(OUT), "new": word(IN) }),
                ),
            ),
            (
                "a new literal out with a return_dtype",
                replaced("Enum", word(OUT), word(IN), Some(ORDERED)),
            ),
            (
                "a default literal out with a return_dtype",
                replaced("Enum", word(IN), word(OUT), Some(ORDERED)),
            ),
            (
                "index_of a literal out",
                after("Enum", "Expr.index_of", json!({ "element": word(OUT) })),
            ),
            (
                "shift filled with a literal out",
                after(
                    "Enum",
                    "Expr.shift",
                    json!({ "n": doc::integer_literal(1), "fill_value": word(OUT) }),
                ),
            ),
            (
                "extend_constant a literal out",
                after(
                    "Enum",
                    "Expr.extend_constant",
                    json!({ "value": word(OUT), "n": doc::integer_literal(1) }),
                ),
            ),
            (
                "set_union with a literal out",
                after("List of Enum", "Expr.list.set_union", other(list_word(OUT))),
            ),
            (
                "a literal out cast to the Enum",
                followed(
                    word(OUT),
                    "Expr.cast",
                    json!({ "dtype": doc::dtype(ORDERED) }),
                ),
            ),
            (
                "a condition of an Enum and a literal out",
                condition(&column("Enum"), &word(OUT)),
            ),
            (
                "a number given String below an Enum",
                after(
                    "Enum",
                    "Expr.lt",
                    other(literal(json!({ "integer": 65_535 }), Some("String"))),
                ),
            ),
            // A string literal that fills an Enum.
            (
                "fill_null with a literal",
                after("Enum", "Expr.fill_null", json!({ "value": word(IN) })),
            ),
            (
                "coalesce of an Enum and a literal",
                two("polars.coalesce", column("Enum"), word(IN)),
            ),
            (
                "coalesce of a literal and an Enum",
                two("polars.coalesce", word(IN), column("Enum")),
            ),
            (
                "fill_null of a list with a list literal",
                after(
                    "List of Enum",
                    "Expr.fill_null",
                    json!({ "value": list_word(IN) }),
                ),
            ),
            (
                "shift of a list filled with a list literal",
                after(
                    "List of Enum",
                    "Expr.shift",
                    json!({ "n": doc::integer_literal(1), "fill_value": list_word(IN) }),
                ),
            ),
        ],
    )
}

#[derive(Default)]
struct Decided {
    expression: Option<Value>,
    context: Option<Context>,
    rows: Option<TableRows>,
    engine: Option<Engine>,
}

#[test]
fn each_rule_of_the_categories_is_what_polars_says_in_each_engine_and_on_no_rows() {
    Grid::new("categorical-rules")
        .axis(decided("call"), |point: &mut Decided, expression| {
            point.expression = Some(expression.clone());
        })
        .axis(places(), |point, context| point.context = Some(*context))
        .axis(
            Choices::of(
                "rows",
                [
                    ("three rows, a null among them", TableRows::AsTheyAre),
                    ("no rows", TableRows::None),
                ],
            ),
            |point, rows| point.rows = Some(*rows),
        )
        .axis(
            Choices::of(
                "engine",
                [
                    ("in memory", Engine::InMemory),
                    ("streaming", Engine::Streaming),
                ],
            ),
            |point, engine| point.engine = Some(*engine),
        )
        .judge(|point| {
            let built = contexts::at_with(
                point.context.expect("a context"),
                point.expression.clone().expect("a call"),
                shaped(&table(), point.rows.expect("rows")),
                World::get().other().clone(),
            );
            question().on(point.engine.expect("an engine")).judge(built)
        })
        .assert_agree(&known_decided(), 1);
}

fn known_decided() -> Vec<Known<Cell>> {
    let walk = |pattern: Pattern, reason, words| {
        Known::new(Cell::WalkRefusesOnly, pattern, reason).saying(words)
    };
    let no_rows = || Pattern::new().is("rows", "no rows");
    vec![
        walk(no_rows(), NO_ROWS_COMPARED, "rule categories-are-the-same"),
        walk(
            no_rows().one_of(
                "call",
                [
                    "lt a literal out",
                    "is_between a literal out",
                    "replace a literal out",
                    "a number given String below an Enum",
                ],
            ),
            NO_ROWS_CAST,
            "rule enum-literal-is-a-category",
        ),
        walk(
            Pattern::new().one_of(
                "call",
                [
                    "index_of a literal out",
                    "shift filled with a literal out",
                    "extend_constant a literal out",
                    "set_union with a literal out",
                    "a new literal out with a return_dtype",
                    "a default literal out with a return_dtype",
                ],
            ),
            NO_CATEGORY,
            "rule enum-literal-is-a-category",
        ),
        walk(
            Pattern::new().one_of(
                "call",
                [
                    "fill_null with a literal",
                    "coalesce of an Enum and a literal",
                    "coalesce of a literal and an Enum",
                    "fill_null of a list with a list literal",
                    "shift of a list filled with a list literal",
                ],
            ),
            ENUM_FILL,
            "rule enum-fill-takes-no-string-literal",
        ),
    ]
}

/// The dtypes of the column `on` of a `pivot` and of its `on_columns`.
fn pivot_dtypes(name: &'static str) -> Choices<&'static str> {
    Choices::of(name, SCALARS.map(|label| (label, label)))
}

/// The aggregate of a `pivot`, which reads the values of a group as `element()`: none, its first
/// value, and its first value below a literal that is no category, which the categories of the
/// values decide.
fn aggregates() -> Choices<Option<Value>> {
    let first = || {
        followed(
            doc::expression_from(doc::call("polars.element", json!({})), Vec::new()),
            "Expr.first",
            json!({}),
        )
    };
    Choices::of(
        "aggregate",
        [
            ("none", None),
            ("the first element", Some(first())),
            (
                "the first element below a literal out",
                Some(followed(first(), "Expr.lt", json!({ "other": word(OUT) }))),
            ),
        ],
    )
}

#[derive(Default)]
struct Pivoted {
    on: Option<&'static str>,
    on_columns: Option<&'static str>,
    aggregate: Option<Option<Value>>,
    rows: Option<TableRows>,
    engine: Option<Engine>,
}

/// The column `name` of the dtype of the column labelled `label`, of the values `"1"` and `"3"`.
fn two_of(label: &str, name: &str) -> Series {
    let dtype = dtypes()
        .into_iter()
        .find(|(held, _)| *held == label)
        .map(|(_, dtype)| dtype)
        .expect("a dtype of these grids");
    strings(&[Some("1"), Some("3")], name)
        .cast(&dtype)
        .expect("strings cast to the dtype")
}

#[test]
fn a_pivot_of_on_columns_of_each_dtype_is_what_polars_says() {
    Grid::new("categorical-pivot")
        .axis(pivot_dtypes("on"), |point: &mut Pivoted, label| {
            point.on = Some(*label);
        })
        .axis(pivot_dtypes("on_columns"), |point, label| {
            point.on_columns = Some(*label);
        })
        .axis(aggregates(), |point, aggregate| {
            point.aggregate = Some(aggregate.clone());
        })
        .axis(
            Choices::of(
                "rows",
                [
                    ("two rows", TableRows::AsTheyAre),
                    ("no rows", TableRows::None),
                ],
            ),
            |point, rows| point.rows = Some(*rows),
        )
        .axis(
            Choices::of(
                "engine",
                [
                    ("in memory", Engine::InMemory),
                    ("streaming", Engine::Streaming),
                ],
            ),
            |point, engine| point.engine = Some(*engine),
        )
        .judge(|point| {
            let on = two_of(point.on.expect("on"), "on");
            let working = DataFrame::new(
                2,
                vec![
                    Series::new("k".into(), [1_i64, 1]).into(),
                    on.into(),
                    two_of("Enum", "v").into(),
                ],
            )
            .expect("columns of two rows");
            let on_columns = DataFrame::new(
                2,
                vec![two_of(point.on_columns.expect("on_columns"), "on").into()],
            )
            .expect("one column of two rows");
            let mut arguments = json!({
                "on": doc::columns(&["on"]),
                "on_columns": { "table": "on_columns" },
                "index": doc::columns(&["k"]),
                "values": doc::columns(&["v"]),
            });
            if let Some(aggregate) = point.aggregate.clone().expect("an aggregate") {
                arguments["aggregate_function"] = aggregate;
            }
            let built = Case::of_step(
                "LazyFrame.pivot",
                arguments,
                shaped(&working, point.rows.expect("rows")),
                Connections::new().table("on_columns", on_columns),
            );
            question().on(point.engine.expect("an engine")).judge(built)
        })
        .assert_agree(&known_pivot(), 1);
}

fn known_pivot() -> Vec<Known<Cell>> {
    vec![
        Known::new(
            Cell::WalkRefusesOnly,
            Pattern::new()
                .is("aggregate", "the first element below a literal out")
                .is("rows", "no rows")
                .is("engine", "streaming"),
            NO_ROWS_CAST,
        )
        .saying("rule enum-literal-is-a-category"),
        Known::new(
            Cell::WalkRefusesOnly,
            Pattern::new()
                .is("rows", "no rows")
                .is("engine", "streaming"),
            NO_ROWS_COMPARED,
        )
        .saying("rule categories-are-the-same"),
    ]
}

/// As many categories as the walk carries: 1,000.
const WALKED: usize = 1_000;

fn many_categories(count: usize) -> DataType {
    let words: Vec<String> = (0..count).map(|at| format!("c{at}")).collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    enumeration(&words)
}

fn bounded_table(dtype: &DataType) -> DataFrame {
    let mut frame = World::get().of(&[]);
    let values = strings(&[Some("c0"), None, Some("c1")], "e")
        .cast(dtype)
        .expect("the categories");
    frame.with_column(values.into()).expect("three rows");
    frame
}

/// A call of an `Enum` column given a string literal that the walk reads by the categories.
fn reading(call: &str, value: &str) -> Value {
    let column = doc::column("e");
    let string = word(value);
    match call {
        "lt" => followed(column, "Expr.lt", json!({ "other": string })),
        "replace" => followed(
            column,
            "Expr.replace",
            json!({ "old": word("c0"), "new": string }),
        ),
        "fill_null" => followed(column, "Expr.fill_null", json!({ "value": string })),
        "index_of" => followed(column, "Expr.index_of", json!({ "element": string })),
        "when" => condition(&string, &column),
        "to_physical" => followed(column, "Expr.to_physical", json!({})),
        "upper_bound" => followed(column, "Expr.upper_bound", json!({})),
        _ => followed(column, "Expr.eq", json!({ "other": string })),
    }
}

#[derive(Default)]
struct Bound {
    count: Option<usize>,
    call: Option<&'static str>,
    value: Option<&'static str>,
}

#[test]
fn a_literal_beside_an_enum_on_each_side_of_the_bound_of_the_categories_is_what_polars_says() {
    let calls = [
        "lt",
        "eq",
        "replace",
        "fill_null",
        "index_of",
        "when",
        "to_physical",
        "upper_bound",
    ];
    Grid::new("categorical-bound")
        .axis(
            Choices::of(
                "categories",
                [("the most walked", WALKED), ("one more", WALKED + 1)],
            ),
            |point: &mut Bound, count| point.count = Some(*count),
        )
        .axis(
            Choices::of("call", calls.map(|call| (call, call))),
            |point, call| point.call = Some(*call),
        )
        .axis(
            Choices::of("value", [("a category", "c1"), ("no category", OUT)]),
            |point, value| point.value = Some(*value),
        )
        .judge(|point| {
            let dtype = many_categories(point.count.expect("a count"));
            let expression = reading(point.call.expect("a call"), point.value.expect("a value"));
            question().judge(contexts::at_with(
                Context::step(Outer::Select),
                expression,
                bounded_table(&dtype),
                World::get().other().clone(),
            ))
        })
        .assert_agree(&known_bound(), 1);
}

fn known_bound() -> Vec<Known<Cell>> {
    vec![
        Known::new(
            Cell::WalkRefusesOnly,
            Pattern::new().is("call", "fill_null"),
            ENUM_FILL,
        )
        .saying("rule enum-fill-takes-no-string-literal"),
        Known::new(
            Cell::WalkRefusesOnly,
            Pattern::new()
                .is("call", "index_of")
                .is("categories", "the most walked")
                .is("value", "no category"),
            NO_CATEGORY,
        )
        .saying("rule enum-literal-is-a-category"),
        Known::new(
            Cell::PolarsRefusesOnly,
            Pattern::new()
                .one_of("call", ["lt", "replace", "when"])
                .is("categories", "one more")
                .is("value", "no category"),
            "the walk carries no categories past its bound, so it does not judge the literal, \
             which Polars casts to the `Enum` (#621)",
        )
        .saying("conversion from `str` to `enum` failed"),
    ]
}

/// The column of strings held in lists, beside the columns of these grids.
const LIST_OF_STRING: &str = "List of String";
/// The columns of nested values of an `Enum`, beside the columns of these grids.
const LIST_OF_ENUM_REVERSED: &str = "List of Enum reversed";
const ARRAY_OF_ENUM_REVERSED: &str = "Array of Enum reversed";
const LIST_OF_ARRAY: &str = "List of Array of Enum";
const ARRAY_OF_LIST: &str = "Array of List of Enum";

/// The columns that the grids of the results read besides those of [`dtypes`], with their dtypes.
fn result_dtypes() -> [(&'static str, DataType); 5] {
    let list = |dtype: DataType| DataType::List(Box::new(dtype));
    let array = |dtype: DataType| DataType::Array(Box::new(dtype), 2);
    let ordered = || enumeration(&["1", "3"]);
    let reversed = || enumeration(&["3", "1"]);
    [
        (LIST_OF_STRING, list(DataType::String)),
        (LIST_OF_ENUM_REVERSED, list(reversed())),
        (ARRAY_OF_ENUM_REVERSED, array(reversed())),
        (LIST_OF_ARRAY, list(array(ordered()))),
        (ARRAY_OF_LIST, array(list(ordered()))),
    ]
}

/// The table of the columns of these grids and those of [`result_dtypes`].
fn results_table() -> DataFrame {
    static TABLE: std::sync::LazyLock<DataFrame> =
        std::sync::LazyLock::new(|| table_with(&result_dtypes()));
    TABLE.clone()
}

fn results_case(expression: Result<Value, String>) -> Result<Case, String> {
    contexts::at_with(
        Context::step(Outer::Select),
        expression?,
        results_table(),
        World::get().other().clone(),
    )
}

fn first_of(label: &str) -> Value {
    doc::column_then(&name_of(label), vec![doc::call("Expr.first", json!({}))])
}

/// What reads the result of a call: nothing, a method that follows it, a method of a column that is
/// given it, or `coalesce`, which is given it after a column.
#[derive(Clone)]
enum ReadBy {
    Nothing,
    Follows(&'static str, Value),
    GivenTo(&'static str, &'static str),
    CoalescedAfter(&'static str),
}

/// The calls that follow the result of a call and that a rule of the categories decides, the calls
/// that read its dtype, and calls that are given it. Each compares with the first value of a
/// column, so that the count of the values does not decide it, but for those that are given the
/// result.
fn result_reads() -> Choices<ReadBy> {
    let compared = |label: &str| ReadBy::Follows("Expr.eq", json!({ "other": first_of(label) }));
    let follows = ReadBy::Follows;
    Choices::of(
        "read by",
        [
            ("nothing", ReadBy::Nothing),
            (
                "below a literal out",
                follows("Expr.lt", json!({ "other": word(OUT) })),
            ),
            ("equal to an Enum", compared("Enum")),
            ("equal to an Enum reversed", compared("Enum reversed")),
            ("equal to a Categorical", compared("Categorical")),
            (
                "filled with a literal",
                follows("Expr.fill_null", json!({ "value": word(OUT) })),
            ),
            (
                "in union with a literal list out",
                follows("Expr.list.set_union", json!({ "other": list_of(OUT) })),
            ),
            (
                "holding an Enum reversed",
                follows(
                    "Expr.list.contains",
                    json!({ "item": first_of("Enum reversed") }),
                ),
            ),
            ("to_physical", follows("Expr.to_physical", json!({}))),
            ("str.len_bytes", follows("Expr.str.len_bytes", json!({}))),
            ("given to eq of an Enum", ReadBy::GivenTo("Enum", "Expr.eq")),
            (
                "given to eq of an Enum reversed",
                ReadBy::GivenTo("Enum reversed", "Expr.eq"),
            ),
            (
                "given to eq of a List of Array of Enum",
                ReadBy::GivenTo(LIST_OF_ARRAY, "Expr.eq"),
            ),
            (
                "given to eq of an Array of List of Enum",
                ReadBy::GivenTo(ARRAY_OF_LIST, "Expr.eq"),
            ),
            (
                "coalesced after a List of Array of Enum",
                ReadBy::CoalescedAfter(LIST_OF_ARRAY),
            ),
        ],
    )
}

fn read_result(expression: Value, by: &ReadBy) -> Value {
    match by {
        ReadBy::Nothing => expression,
        ReadBy::Follows(entry, arguments) => followed(expression, entry, arguments.clone()),
        ReadBy::GivenTo(label, entry) => followed(
            doc::column(&name_of(label)),
            entry,
            json!({ "other": expression }),
        ),
        ReadBy::CoalescedAfter(label) => doc::expression_from(
            doc::call(
                "polars.coalesce",
                json!({
                    "exprs": doc::column(&name_of(label)),
                    "more_exprs": doc::many(vec![expression]),
                }),
            ),
            Vec::new(),
        ),
    }
}

/// The pairs of values of which the first is a `String` and the second holds categories, in both
/// orders, and pairs of values that hold categories.
fn mixed_pairs(name: &'static str) -> Choices<(Value, Value)> {
    let column = |label: &str| doc::column(&name_of(label));
    let pairs = [
        ("String", column("String"), "Enum", column("Enum")),
        (
            "String",
            column("String"),
            "Enum reversed",
            column("Enum reversed"),
        ),
        (
            "String",
            column("String"),
            "Categorical",
            column("Categorical"),
        ),
        (
            "List of String",
            column(LIST_OF_STRING),
            "List of Enum",
            column("List of Enum"),
        ),
        ("literal out", word(OUT), "Enum", column("Enum")),
        ("literal in", word(IN), "Categorical", column("Categorical")),
        (
            "Array of Enum",
            column("Array of Enum"),
            "Array of Enum reversed",
            column(ARRAY_OF_ENUM_REVERSED),
        ),
    ];
    let mut held: Vec<(String, (Value, Value))> = Vec::new();
    for (one, first, other, second) in pairs {
        held.push((format!("{one}, {other}"), (first.clone(), second.clone())));
        held.push((format!("{other}, {one}"), (second, first)));
    }
    for label in [
        "Enum",
        "Categorical",
        "List of Enum",
        LIST_OF_ENUM_REVERSED,
        "Array of Enum",
        ARRAY_OF_ENUM_REVERSED,
        LIST_OF_ARRAY,
    ] {
        held.push((format!("{label}, {label}"), (column(label), column(label))));
    }
    Choices::of(name, held)
}

#[derive(Default)]
struct Results {
    function: Option<&'static Entry>,
    values: Option<(Value, Value)>,
    read: Option<ReadBy>,
}

#[test]
fn a_call_that_follows_the_result_of_a_function_is_what_polars_says() {
    let functions = axes::entries("function", Applies::Function).keep_unless(|_, entry| {
        (!entry
            .parameters()
            .iter()
            .any(|parameter| matches!(parameter.kind(), Kind::Expression(_))))
        .then(|| "it takes no expression".to_owned())
    });
    Grid::new("categorical-results")
        .axis(functions, |point: &mut Results, entry| {
            point.function = Some(*entry);
        })
        .axis(mixed_pairs("values"), |point, values| {
            point.values = Some(values.clone());
        })
        .axis(result_reads(), |point, by| point.read = Some(by.clone()))
        .judge(|point| {
            let entry = point.function.expect("a function");
            let (first, second) = point.values.clone().expect("values");
            let expression = arguments_of(entry, &first, &second).map(|arguments| {
                read_result(
                    doc::expression_from(doc::call(entry.id().as_str(), arguments), Vec::new()),
                    point.read.as_ref().expect("a read"),
                )
            });
            question().judge(results_case(expression))
        })
        .assert_agree(&known_results(), 1);
}

/// `coalesce` of a `String` literal and a `Categorical`, whose plan Polars does not keep.
const PLANNED_STRING: &str = "Polars plans a `String` for `coalesce` of a `String` literal and a \
    `Categorical` and gives the `Categorical`, so the walk tells a `String`, which holds no \
    categories, and the call that follows fails on the `Categorical`: a Polars bug candidate \
    (#292)";

/// The pairs of lists of one `Enum`, of which `concat_arr` makes an array of lists and
/// `polars.list` a list of lists. The pair of lists of arrays has a line of its own.
const OF_TWO_LISTS: &[&str] = &[
    "List of Enum, List of Enum",
    "List of Enum reversed, List of Enum reversed",
];

/// The pairs of a list of an `Enum` and a list of strings, of which `polars.list` makes a list of
/// lists.
const OF_AN_ENUM_AND_A_STRING_LIST: &[&str] = &[
    "List of Enum, List of String",
    "List of String, List of Enum",
];

/// The pairs of arrays, of which `concat_list` and `polars.list` make a list of arrays.
const OF_TWO_ARRAYS: &[&str] = &[
    "Array of Enum, Array of Enum",
    "Array of Enum reversed, Array of Enum reversed",
];

/// The line of `to_physical` of what `function` gathers of the pairs `values`, which has no class.
fn gathered_to_physical(function: &'static str, values: &'static [&'static str]) -> Known<Cell> {
    Known::new(
        Cell::CannotTellPolarsAllows,
        Pattern::new()
            .is("function", function)
            .one_of("values", values.iter().copied())
            .is("read by", "to_physical"),
        "what gathers lists or arrays can be a list or an array of them, which has no class \
         (#237)",
    )
    .saying("is not known")
}

fn known_results() -> Vec<Known<Cell>> {
    let walk = |pattern: Pattern, reason, words| {
        Known::new(Cell::WalkRefusesOnly, pattern, reason).saying(words)
    };
    let coalesce = || Pattern::new().is("function", "polars.coalesce");
    vec![
        walk(
            coalesce().one_of("values", ["Enum, literal out", "literal out, Enum"]),
            ENUM_FILL,
            "rule enum-fill-takes-no-string-literal",
        ),
        walk(
            Pattern::new()
                .is("values", "Enum, Enum")
                .is("read by", "filled with a literal"),
            ENUM_FILL,
            "rule enum-fill-takes-no-string-literal",
        ),
        walk(
            Pattern::new()
                .one_of(
                    "values",
                    [
                        "Enum, Enum",
                        "List of Enum, List of Enum",
                        "List of Enum reversed, List of Enum reversed",
                    ],
                )
                .is("read by", "in union with a literal list out"),
            NO_CATEGORY,
            "rule enum-literal-is-a-category",
        ),
        walk(
            Pattern::new()
                .one_of("function", ["polars.coalesce", "polars.sum_horizontal"])
                .is("values", "Categorical, String"),
            PLANNED,
            "the schema says Categorical",
        ),
        Known::new(
            Cell::PolarsRefusesOnly,
            coalesce().is("values", "literal in, Categorical").one_of(
                "read by",
                [
                    "equal to an Enum",
                    "equal to an Enum reversed",
                    "str.len_bytes",
                    "given to eq of an Enum",
                    "given to eq of an Enum reversed",
                ],
            ),
            PLANNED_STRING,
        ),
        gathered_to_physical("polars.concat_arr", OF_TWO_LISTS),
        gathered_to_physical("polars.concat_list", OF_TWO_ARRAYS),
        gathered_to_physical("polars.list", OF_TWO_LISTS),
        gathered_to_physical("polars.list", OF_AN_ENUM_AND_A_STRING_LIST),
        gathered_to_physical("polars.list", OF_TWO_ARRAYS),
        Known::new(
            Cell::CannotTellPolarsAllows,
            Pattern::new().is("values", "List of Array of Enum, List of Array of Enum"),
            LIST_OF_ARRAYS_HAS_NO_CLASS,
        )
        .saying("the dtype of an argument of"),
        Known::new(
            Cell::CannotTellPolarsAllows,
            Pattern::new().is("read by", "coalesced after a List of Array of Enum"),
            LIST_OF_ARRAYS_HAS_NO_CLASS,
        )
        .saying("the dtype of an argument of `polars.coalesce` is not known"),
        Known::new(
            Cell::CannotTellPolarsAllows,
            Pattern::new().one_of("read by", GIVEN_TO_EQ_OF_NO_CLASS),
            LIST_OF_ARRAYS_HAS_NO_CLASS,
        )
        .saying("is not known"),
    ]
    .into_iter()
    .chain(
        // The assertion on the dtype of a chunk is one of a debug build of Polars.
        cfg!(debug_assertions).then(|| {
            Known::new(
                Cell::PolarsPanicked,
                Pattern::new()
                    .is("function", "polars.concat_arr")
                    .one_of(
                        "values",
                        [
                            "Array of Enum, Array of Enum",
                            "Array of Enum reversed, Array of Enum reversed",
                        ],
                    )
                    .is("read by", "to_physical"),
                "a debug build of Polars asserts the dtype of each chunk of the physical integers \
                 of `concat_arr` of two `Array`s of an `Enum`, which a chunk does not have with 3 \
                 threads or more, and has with 1 or 2; a release build gives the integers (Polars \
                 bug candidate, #292)",
            )
            .saying("assertion `left == right` failed")
            .shared()
        }),
    )
    .collect()
}

#[derive(Default)]
struct MethodResults {
    parameter: Option<Param>,
    values: Option<(&'static str, &'static str)>,
    read: Option<ReadBy>,
}

#[test]
fn a_call_that_follows_the_result_of_a_method_of_two_values_is_what_polars_says() {
    let pairs = [
        ("String", "Enum"),
        ("Enum", "String"),
        ("Enum reversed", "String"),
        ("String", "Categorical"),
        ("Categorical", "String"),
        ("List of String", "List of Enum"),
        ("List of Enum", "List of String"),
        ("Enum", "Enum"),
        ("Array of Enum", "Array of Enum"),
        (LIST_OF_ARRAY, LIST_OF_ARRAY),
    ];
    Grid::new("categorical-method-results")
        .axis(
            parameters("parameter"),
            |point: &mut MethodResults, parameter| {
                point.parameter = Some(*parameter);
            },
        )
        .axis(
            Choices::of(
                "receiver and argument",
                pairs.map(|(one, other)| (format!("{one}, {other}"), (one, other))),
            ),
            |point, values| point.values = Some(*values),
        )
        .axis(result_reads(), |point, by| point.read = Some(by.clone()))
        .judge(|point| {
            let parameter = point.parameter.as_ref().expect("a parameter");
            let (receiver, argument) = point.values.expect("values");
            let dtype = dtypes()
                .into_iter()
                .chain(result_dtypes())
                .find(|(label, _)| *label == receiver)
                .expect("a dtype of these grids")
                .1;
            let column = made(receiver, &dtype).0;
            let expression = method(
                parameter,
                doc::column(&column.name),
                &doc::column(&name_of(argument)),
                &column,
            )
            .map(|expression| read_result(expression, point.read.as_ref().expect("a read")));
            question().judge(results_case(expression))
        })
        .assert_agree(&known_method_results(), 1);
}

fn known_method_results() -> Vec<Known<Cell>> {
    let walk = |pattern: Pattern, reason, words| {
        Known::new(Cell::WalkRefusesOnly, pattern, reason).saying(words)
    };
    let parameter = |label: &'static str| Pattern::new().is("parameter", label);
    let enum_receiver = || {
        Pattern::new().one_of(
            "receiver and argument",
            ["Enum, Enum", "Enum, String", "Enum reversed, String"],
        )
    };
    vec![
        Known::new(
            Cell::PolarsPanicked,
            Pattern::new()
                .contains_one_of("parameter", ["Expr.list.set_"])
                .is(
                    "receiver and argument",
                    "List of Array of Enum, List of Array of Enum",
                ),
            "the walk cannot tell what a set gives of a list of arrays, which has no class, and \
             Polars' kernel of the sets takes no array and panics (#826)",
        )
        .saying("not implemented for dtype Array"),
        walk(
            enum_receiver()
                .one_of(
                    "parameter",
                    [
                        "Expr.append(other)",
                        "Expr.fill_null(value)",
                        "Expr.replace(old)",
                    ],
                )
                .is("read by", "filled with a literal"),
            ENUM_FILL,
            "rule enum-fill-takes-no-string-literal",
        ),
        walk(
            parameter("Expr.list.concat(other)")
                .is("receiver and argument", "Enum, Enum")
                .is("read by", "in union with a literal list out"),
            NO_CATEGORY,
            "rule enum-literal-is-a-category",
        ),
        walk(
            parameter("Expr.is_in(other)"),
            IS_IN,
            "rule is-in-takes-a-list",
        ),
        walk(
            parameter("Expr.fill_nan(value)").one_of(
                "receiver and argument",
                ["Enum, Enum", "Array of Enum, Array of Enum"],
            ),
            "Polars evaluates no fill of a column by itself, where the tables measured a fill by \
             another column, on which `fill_nan` fails (#292)",
            "`is_not_nan` operation not supported",
        ),
        walk(
            parameter("Expr.fill_null(value)").is("receiver and argument", "Categorical, String"),
            PLANNED,
            "the schema says Categorical",
        ),
        walk(
            Pattern::new()
                .contains_one_of("parameter", ["Expr.list.set_"])
                .is("receiver and argument", "List of Enum, List of String"),
            PLANNED,
            "the schema says List(",
        ),
        Known::new(
            Cell::PolarsRefusesOnly,
            parameter("Expr.str.replace_all(value)").one_of(
                "receiver and argument",
                ["String, Enum", "String, Categorical"],
            ),
            "the values of the column hold a null, which Polars refuses as the replacement in the \
             streaming engine with 3 threads or more, and takes with 1 or 2 (#292)",
        )
        .saying("value cannot be 'null'")
        .shared(),
        Known::new(
            Cell::CannotTellPolarsAllows,
            Pattern::new().one_of(
                "parameter",
                ["Expr.replace_strict(old)", "Expr.replace_strict(default)"],
            ),
            "`new` or `default` is of another dtype than the values replaced, and the walk tells no \
             dtype of such a replacement, so it judges no call after it (#686)",
        )
        .saying("is not known"),
        Known::new(
            Cell::CannotTellPolarsAllows,
            Pattern::new().is(
                "receiver and argument",
                "List of Array of Enum, List of Array of Enum",
            ),
            LIST_OF_ARRAYS_HAS_NO_CLASS,
        )
        .saying("is not known"),
        Known::new(
            Cell::CannotTellPolarsAllows,
            parameter("Expr.list.concat(other)")
                .is("receiver and argument", "Array of Enum, Array of Enum"),
            "`list.concat` of two `Array`s gives a list of arrays, which has no class (#237)",
        )
        .saying("is not known"),
    ]
}

/// The labels of [`given_dtypes`] that give a dtype.
const DTYPES_GIVEN: [&str; 8] = [
    "Categorical",
    "Enum",
    "Enum reversed",
    "String",
    "Int64",
    "List(Categorical)",
    "List(Enum)",
    "List(String)",
];

/// The dtypes that `repeat` and the `schema` of `polars.struct` are given.
fn given_dtypes() -> Choices<Option<&'static str>> {
    Choices::of(
        "dtype",
        [
            ("none", None),
            ("Categorical", Some("Categorical")),
            ("Enum", Some(ORDERED)),
            ("Enum reversed", Some(REVERSED)),
            ("String", Some("String")),
            ("Int64", Some("Int64")),
            ("List(Categorical)", Some("List(Categorical)")),
            ("List(Enum)", Some("List(Enum(categories=['1', '3']))")),
            ("List(String)", Some("List(String)")),
        ],
    )
}

/// A call that is given a dtype: its form, the value and the dtype.
fn given_a_dtype(form: &str, value: &Value, dtype: Option<&str>) -> Value {
    if form == "repeat" {
        let mut arguments = json!({ "value": value, "n": doc::integer_literal(3) });
        if let Some(dtype) = dtype {
            arguments["dtype"] = doc::dtype(dtype);
        }
        return doc::expression_from(doc::call("polars.repeat", arguments), Vec::new());
    }
    let named = followed(
        value.clone(),
        "Expr.alias",
        json!({ "name": doc::string("x") }),
    );
    let mut arguments = json!({ "exprs": doc::many(vec![named]) });
    if let Some(dtype) = dtype {
        arguments["schema"] = json!({ "pairs": [[{ "columns": ["x"] }, doc::dtype(dtype)]] });
    }
    followed(
        doc::expression_from(doc::call("polars.struct", arguments), Vec::new()),
        "Expr.struct.field",
        json!({ "name": { "field": "x" } }),
    )
}

/// The values that `repeat` and `polars.struct` are given.
fn given_values() -> Choices<Value> {
    Choices::of(
        "value",
        [
            ("the first Enum", first_of("Enum")),
            ("the first Enum reversed", first_of("Enum reversed")),
            ("the first Categorical", first_of("Categorical")),
            ("the first String", first_of("String")),
            ("the first List of Enum", first_of("List of Enum")),
            ("the first Array of Enum", first_of("Array of Enum")),
            ("a literal in", word(IN)),
            ("a literal out", word(OUT)),
            (
                "an integer",
                literal(json!({ "integer": 1 }), Some("Int64")),
            ),
            (
                "the first Struct of an Enum",
                followed(struct_of_one(&name_of("Enum")), "Expr.first", json!({})),
            ),
        ],
    )
}

#[derive(Default)]
struct Given {
    form: Option<&'static str>,
    value: Option<Value>,
    dtype: Option<Option<&'static str>>,
    read: Option<ReadBy>,
}

#[test]
fn the_dtype_that_repeat_and_struct_are_given_decides_the_categories() {
    Grid::new("categorical-given")
        .axis(
            Choices::of("call", ["repeat", "struct"].map(|form| (form, form))),
            |point: &mut Given, form| point.form = Some(*form),
        )
        .axis(given_values(), |point, value| {
            point.value = Some(value.clone())
        })
        .axis(given_dtypes(), |point, dtype| point.dtype = Some(*dtype))
        .axis(result_reads(), |point, by| point.read = Some(by.clone()))
        .judge(|point| {
            let expression = read_result(
                given_a_dtype(
                    point.form.expect("a call"),
                    point.value.as_ref().expect("a value"),
                    point.dtype.expect("a dtype"),
                ),
                point.read.as_ref().expect("a read"),
            );
            question().judge(results_case(Ok(expression)))
        })
        .assert_agree(&known_given(), 1);
}

fn known_given() -> Vec<Known<Cell>> {
    let walk = |pattern: Pattern, reason, words| {
        Known::new(Cell::WalkRefusesOnly, pattern, reason).saying(words)
    };
    let a_struct = || Pattern::new().is("value", "the first Struct of an Enum");
    let repeat = || Pattern::new().is("call", "repeat");
    let lists = || Pattern::new().one_of("dtype", ["List(Categorical)", "List(Enum)"]);
    let no_option_line = "the option table holds no line for a list of a `Categorical` or an \
        `Enum` as the `dtype` of `repeat`, so the walk allows the cast that Polars refuses (#456)";
    vec![
        walk(
            Pattern::new()
                .one_of("dtype", ["none", "Enum", "Enum reversed"])
                .is("read by", "filled with a literal"),
            ENUM_FILL,
            "rule enum-fill-takes-no-string-literal",
        ),
        walk(
            repeat()
                .is("value", "the first Struct of an Enum")
                .one_of("dtype", ["Categorical", "Enum", "Enum reversed"]),
            "Polars gives the `dtype` of `repeat` to the field of a `Struct` value and plans the \
             `dtype`, so the rows hold a `Struct` under it, which this judge, comparing what each \
             accepts, does not see: the rule refuses the cast",
            "rule cast-gives-the-named-dtype",
        ),
        walk(
            Pattern::new()
                .one_of(
                    "value",
                    ["the first List of Enum", "the first Array of Enum"],
                )
                .one_of("dtype", ["none", "List(Enum)"])
                .is("read by", "in union with a literal list out"),
            NO_CATEGORY,
            "rule enum-literal-is-a-category",
        ),
        walk(
            repeat().one_of(
                "read by",
                ["given to eq of an Enum", "given to eq of an Enum reversed"],
            ),
            "`repeat` gives three values, which the walk counts apart from the rows of the column \
             that is given them, and the table holds three rows, so Polars takes them by chance \
             (#232)",
            "rule values-meet-in-count",
        ),
        walk(
            a_struct()
                .is("dtype", "none")
                .is("read by", "filled with a literal"),
            "the value holds no null to fill, so Polars converts no `Struct` to the literal's \
             `String`, as the data decide",
            "conversion from `struct[",
        ),
        Known::new(
            Cell::PolarsRefusesOnly,
            lists().is("call", "repeat"),
            no_option_line,
        )
        .saying("cannot cast categorical types to List("),
        Known::new(
            Cell::PolarsRefusesOnly,
            lists().is("call", "repeat"),
            no_option_line,
        )
        .saying("to list type is not supported"),
        Known::new(
            Cell::BuildRefusesOnly,
            Pattern::new()
                .is("call", "struct")
                .one_of("dtype", DTYPES_GIVEN),
            "the catalogue builds no `polars.struct` with a `schema`, by design: a step casts each \
             of its values instead. The walk reads the fields from the `schema`, which no cell \
             holds to Polars",
        ),
    ]
}
