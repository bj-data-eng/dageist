//! The grids of this file hold a group by of a table, and the aggregation of each group, to Polars.
//! They check that the walk and Polars both allow or both refuse the step of each cell.
//!
//! Every column of the world of a class is grouped and aggregated, and every cell is run on its
//! rows:
//!
//! - a key of every class in every form: the column, named, and followed by every call of the
//!   catalogue, with `maintain_order` each way;
//! - every aggregate of the catalogue ([`axes::aggregates`]) over every class, given by position
//!   and by name;
//! - every call that does not aggregate ([`axes::not_aggregating`]) over every class, alone and
//!   before and after the first value, which gives a list for each group whose dtype the walk holds
//!   to Polars';
//! - every finishing call of a group by with every setting of its options ([`axes::settings`]),
//!   over every class, grouped by a column of integers and by the column itself;
//! - a `having` predicate of every class: the column, its first value and a null and a literal of
//!   every class, followed by every call, and fixed expressions with explicit arguments,
//!   conditional branches and longer expressions. Each is given once and twice, with a separate
//!   control for an empty having;
//! - no key or no aggregate, and group bys whose calls do not end in one finishing call.
//!
//! A run judges every choice of every axis; what one leaves out it names, with why. A quick run
//! keeps one call of each family and behaviour the tables measure, and one class of each dtype
//! group (`axes::dtype_group_of_run`) for the nulls and the literals at the root of a predicate.

use dageist_catalog::allowed::Representative;
use dageist_catalog::{Applies, Entry};
use dageist_engine_contract::{DocumentDtype, TimeZonePolicy};
use dageist_fuzz::grid::{Choices, Grid, Known, Pattern, Scale, Verdicts};
use dageist_polars::polars_types::from_polars_dtype;
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::doc::{
    call, column, column_then, expression_from, float_literal, integer, integer_literal, many,
    named, string_literal, then,
};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::world::{Column, World};
use dageist_polars_fuzz::{fixture_engine, with_engine};
use serde_json::{Value, json};

use super::rolling::{STRING_AS_1D, entries_the_tables_refuse};
use super::shared_lines::{a_number_beside_a_category, a_string_is_no_code, no_value_to_cast};

/// One column of each class of the world.
pub(super) fn classes() -> Choices<Column> {
    World::get().classes("class")
}

fn by(keys: Vec<Value>) -> Value {
    json!({ "by": many(keys) })
}

fn len() -> Value {
    call("LazyGroupBy.len", json!({}))
}

/// The call of `entry` after a value of `column`, each needed parameter given a value.
fn called(entry: &'static Entry, column: &Column) -> Result<Value, String> {
    axes::call_of(entry, Some(column))
}

fn question() -> Question {
    Question::any_refusal().at(Depth::Execution)
}

// ---------------------------------------------------------------------------
// The lines the grids share

const NESTED: [&str; 3] = ["List(", "Array(", "Struct("];

/// Match a call on its own or as part of the label of an expression or a pair of keys.
fn methods(axis: &'static str, entries: &[&str]) -> Pattern {
    if axis == "form" {
        let labels = entries
            .iter()
            .flat_map(|entry| [(*entry).to_owned(), format!("{entry} and n, two keys")]);
        Pattern::new().one_of(axis, labels)
    } else {
        Pattern::new().has_one_of(axis, entries.iter().copied())
    }
}

/// The rolling methods that follow a key.
const ROLLING_BY: [&str; 9] = [
    "Expr.rolling_max_by",
    "Expr.rolling_mean_by",
    "Expr.rolling_median_by",
    "Expr.rolling_min_by",
    "Expr.rolling_quantile_by",
    "Expr.rolling_rank_by",
    "Expr.rolling_std_by",
    "Expr.rolling_sum_by",
    "Expr.rolling_var_by",
];

/// The labels of the classes for which the filler gives a key whose literal `is_the_kind` accepts:
/// the filler gives a method that follows a key the literal of the column's dtype group, an integer
/// for every class but the floats, the strings and the Booleans.
fn classes_given_a_key_that_is(is_the_kind: fn(&Written) -> bool) -> Vec<String> {
    classes()
        .iter()
        .filter(|&(_, held)| is_the_kind(&axes::companion(Some(held))))
        .map(|(label, _)| label.to_owned())
        .collect()
}

/// The window of a rolling method that follows a key, which the common filler gives as the duration
/// 1d, beside the key it gives for a class whose companion is an integer: an integer literal
/// without an explicit dtype, which Polars infers as `Int32`.
fn known_a_duration_window_beside_an_integer_key(axis: &'static str) -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        methods(axis, &ROLLING_BY).one_of(
            "class",
            classes_given_a_key_that_is(|number| matches!(number, Written::Integer(_))),
        ),
        "the window of a method that follows a key is a count of rows (2i) where the key is an \
         integer and a duration (2d) where it is a date or a datetime, and the filler gives every \
         call the duration 1d and, for these classes, an integer literal without an explicit dtype \
         as the key, which Polars infers as `Int32` and refuses the duration beside; the walk \
         leaves the dtype of such a key not known and does not tell from it whether the window is \
         a count of rows or a duration, as it does for a key that is a column of a known class, \
         which the grids of the rolling methods hold (#374)",
    )
    .saying("duration must be a parsed integer")
}

/// The key of a rolling method that follows a key, which the filler gives for a class of floats as
/// a float literal without an explicit dtype.
fn known_a_float_key(axis: &'static str) -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        methods(axis, &ROLLING_BY).one_of(
            "class",
            classes_given_a_key_that_is(|number| matches!(number, Written::Float(_))),
        ),
        "the key the filler gives for a class of floats is a float literal without an explicit \
         dtype, which is a scalar beside the values the window follows, or a float, which Polars \
         reads neither as a temporal value nor as an index; the walk leaves the dtype of a numeric \
         literal without an explicit dtype not known (#227), so that it neither counts such a key \
         as a scalar nor refuses it as a float, as it does for a key that is a column of a known \
         class, which the grids of the rolling methods hold (#374)",
    )
    .saying_one_of(&[
        "must be the same length as values column",
        "for temporal/index column",
    ])
}

/// The exponentially weighted methods that follow a key.
const EWM_BY: [&str; 2] = ["Expr.ewm_mean_by", "Expr.ewm_sum_by"];

/// The key of an exponentially weighted method that follows a key, which the filler gives as a
/// numeric literal without an explicit dtype: a scalar beside the values the method follows, which
/// Polars refuses as a key of another length, or, for a float, as neither a temporal value nor an
/// index.
fn known_a_key_without_dtype_beside_an_ewm_by_method(axis: &'static str) -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        methods(axis, &EWM_BY).one_of(
            "class",
            classes_given_a_key_that_is(|number| {
                matches!(number, Written::Integer(_) | Written::Float(_))
            }),
        ),
        "the key the filler gives for these classes is a numeric literal without an explicit \
         dtype, which is a scalar beside the values the method follows, and Polars refuses a key \
         of another length, or a float, which it reads neither as a temporal value nor as an \
         index; the walk leaves a numeric literal without an explicit dtype not known (#227), so \
         that it neither compares its count with the values' nor refuses it as a float, as it does \
         for a key that is a column of a known class, which the grids of the exponentially \
         weighted methods hold",
    )
    .saying_one_of(&[
        "arguments for `ewm_",
        "expected series to be Float64, Float32, Float16",
    ])
}

/// A key of `interpolate_by` written without an explicit dtype, which the grid gives where the
/// values of the class are numbers: one value beside the values of a group, which the walk, which
/// leaves such a literal not known, does not compare with them.
fn known_a_key_without_dtype_beside_interpolate_by(axis: &'static str) -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        methods(axis, &["Expr.interpolate_by"]).one_of(
            "class",
            classes_given_a_key_that_is(|number| {
                matches!(number, Written::Integer(_) | Written::Float(_))
            }),
        ),
        "the key the filler gives for these classes is a numeric literal without an explicit \
         dtype, which is one value beside the values of a group, and Polars refuses a key of \
         another length; the walk leaves a numeric literal without an explicit dtype not known \
         (#227), so that it does not compare its count with the values'",
    )
    .saying("`by` column must be the same length as Series")
}

/// A numeric literal without an explicit dtype, which the grid gives a method's other arguments,
/// beside a list, an array or a struct.
fn known_a_literal_without_dtype_beside_a_nested_dtype(axis: &'static str) -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        Pattern::new().contains_one_of(axis, NESTED),
        "Polars refuses a numeric literal without an explicit dtype that is compared with a list, \
         an array or a struct, replaces values in it or bounds it: Polars compares, casts and \
         bounds none of them by a numeric literal; the walk allows it (#227)",
    )
    .saying_one_of(&[
        "could not evaluate comparison between",
        "to list type is not supported",
        "to FixedSizeList",
        "must specify one field in the struct",
    ])
}

/// The calls whose lines of the committed tables of dtypes and of options refuse with the schema
/// that Polars resolves in a select, which is another dtype than its rows give.
fn calls_whose_schema_differs_from_the_rows() -> Vec<String> {
    entries_the_tables_refuse(&["the schema says"], |_| true)
}

/// What the tables measured in a select that a group by does not do, which the walk keeps.
fn known_measured_in_a_select() -> Vec<Known<Kind>> {
    let calls = calls_whose_schema_differs_from_the_rows();
    ["method", "form", "then", "predicate"]
        .map(|axis| {
            Known::new(
                Kind::WalkRefusesOnly,
                methods(axis, &calls.iter().map(String::as_str).collect::<Vec<_>>()),
                "in a select Polars resolves a schema of another dtype than the rows give for a \
                 call whose lines of the committed tables refuse with the schema it says, which \
                 the tables refuse; in a group by it does not, and the walk keeps the refusal \
                 the tables record for the method",
            )
            .saying("the schema says")
            .shared()
        })
        .into()
}

/// What the tables do not measure on a list or an array of an inner dtype.
fn known_elements_not_measured() -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        Pattern::new().contains_one_of("class", ["List(", "Array("]),
        "the tables do not measure the method on a list or an array of that inner dtype, which \
         Polars may panic on, so the rule element-dtype-is-measured leaves it out",
    )
    .saying("rule element-dtype-is-measured")
}

fn known_reverse_of_non_numeric_arrays(axis: &'static str) -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        methods(axis, &["Expr.reverse"]).starts("class", "Array("),
        "Polars reverses these arrays through streaming or group aggregation. The in-memory \
         kernel for reversing a column panics on non-numeric arrays, so the walk keeps the \
         refusal by design",
    )
    .saying("rule element-dtype-is-implemented")
}

fn known_cast_target_the_document_cannot_write(axis: &'static str) -> Known<Kind> {
    let columns = classes();
    let unwritable = columns.iter().filter_map(|(label, column)| {
        DocumentDtype::new(from_polars_dtype(&column.dtype), TimeZonePolicy::Validate)
            .is_err()
            .then_some(label)
    });
    Known::new(
        Kind::Unbuildable,
        methods(
            axis,
            &["Expr.cast", "Expr.str.json_decode", "Expr.str.strptime"],
        )
        .one_of("class", unwritable),
        "the grid uses the companion column's dtype as the cast target, and as the dtype \
         `json_decode` and `strptime` are given; this dtype cannot be written in a document, \
         although a column can have it",
    )
    .saying("is not a dtype of a document")
}

/// Required arguments supplied by the common filler in the key, list and predicate grids.
fn known_group_arguments(axis: &'static str) -> Vec<Known<Kind>> {
    let filter = methods(axis, &["Expr.filter"]);
    let filter = if axis == "predicate" {
        filter.is("predicates", "one")
    } else {
        filter
    };
    vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            filter,
            "the grid supplies a numeric literal to Expr.filter in these cells. Polars requires \
             a Boolean there and the walk allows the literal's unresolved dtype (#252)",
        )
        .saying_one_of(&[
            "filter predicate must be of type `Boolean`, got `",
            "invalid series dtype: expected `Boolean`, got `",
        ]),
        Known::new(
            Kind::WalkRefusesOnly,
            methods(axis, &["Expr.is_in"]),
            "the rule is-in-takes-a-list refuses the deprecated form with operands of equal \
             nesting by design, which Polars still accepts for these operands",
        )
        .saying("rule is-in-takes-a-list"),
        Known::new(
            Kind::PolarsRefusesOnly,
            methods(axis, &["Expr.is_in"]).contains_one_of("class", ["List(", "Array("]),
            "Polars refuses membership in a numeric literal without an explicit dtype for a list \
             or array receiver. The walk leaves the literal's dtype unresolved and misses the \
             nesting check (#237)",
        )
        .saying("must be nested"),
        Known::new(
            Kind::PolarsRefusesOnly,
            methods(axis, &["Expr.search_sorted"]),
            "Polars cannot coerce the search value and the receiver to a supertype that \
             search_sorted allows where the grid supplies a numeric literal without an explicit \
             dtype. The walk allows the pair (#227)",
        )
        .saying("in expression 'search_sorted'"),
        Known::new(
            Kind::PolarsRefusesOnly,
            methods(axis, &["Expr.is_close"]),
            "Polars cannot coerce the temporal operand and the numeric literal without an \
             explicit dtype to a supertype that is_close allows. The walk allows the pair (#227)",
        )
        .saying("in expression 'is_close'"),
        Known::new(
            Kind::PolarsRefusesOnly,
            methods(axis, &["Expr.replace_strict"]),
            "a strict replacement without a default must cover every non-null value it sees; \
             the table has values beyond the grid's one mapping, which the data decide",
        )
        .saying("incomplete mapping specified for `replace_strict`"),
        Known::new(
            Kind::PolarsRefusesOnly,
            methods(axis, &["Expr.replace_strict"]),
            "Polars refuses the numeric replacement key without an explicit dtype where it cannot \
             cast the key to the receiver's dtype. The walk allows the key (#227)",
        )
        .saying("cannot use values of type"),
        Known::new(
            Kind::PolarsRefusesOnly,
            methods(axis, &["Expr.search_sorted", "Expr.fill_null"]).starts("class", "Struct("),
            "Polars coerces the struct and the numeric literal without an explicit dtype to a \
             struct whose fields are numeric, then refuses the input's string field values at the \
             cast; the walk allows it",
        )
        .saying("conversion from `struct[2]` to `struct[2]` failed"),
        Known::new(
            Kind::PolarsRefusesOnly,
            methods(axis, &["Expr.lt", "Expr.le", "Expr.gt", "Expr.ge"]).starts("class", "Struct("),
            "Polars refuses ordering a struct beside a numeric literal without an explicit dtype, \
             even after coercing the struct's fields; the walk allows the comparison (#227)",
        )
        .saying_one_of(&[
            "could not evaluate '<' comparison",
            "could not evaluate '<=' comparison",
            "could not evaluate '>' comparison",
            "could not evaluate '>=' comparison",
        ]),
    ]
}

fn known_numeric_arguments(axis: &'static str) -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            methods(axis, &["Expr.fill_null"]).contains_one_of("class", ["List(", "Array("]),
            "Polars refuses the numeric literal without an explicit dtype as a fill where it \
             cannot coerce the receiver and the fill to a supertype that fill_null allows; the \
             walk allows it",
        )
        .saying("in expression 'fill_null'"),
        Known::new(
            Kind::PolarsRefusesOnly,
            methods(
                axis,
                &["Expr.dt.offset_by", "Expr.dt.round", "Expr.dt.truncate"],
            ),
            "Polars needs a duration string for the offset or interval; the walk allows the \
             numeric literal without an explicit dtype that these cells supply (#252)",
        )
        .saying("invalid series dtype: expected `String`, got `"),
        Known::new(
            Kind::PolarsRefusesOnly,
            methods(axis, &["Expr.gather"]),
            "gather requires an integer dtype even for an index of 1.0; the walk allows the \
             floating-point literal (#259)",
        )
        .saying_one_of(&["expected integers as index", "expected: integer type"]),
        Known::new(
            Kind::PolarsRefusesOnly,
            methods(axis, &["Expr.or_", "Expr.xor", "Expr.floordiv"]),
            "the walk allows the numeric literal without an explicit dtype beside Null where \
             Polars refuses bitwise or, exclusive or and floor division on the Null dtype (#245, \
             #252)",
        )
        .saying_one_of(&[
            "`bitor` operation not supported for dtype `null`",
            "`bitxor` operation not supported for dtype `null`",
            "floor_div operation not supported for dtype `null`",
        ]),
    ]
}

/// A string cast to a numeric dtype where the tables were measured with the string `1d`.
fn known_strings_measured_as_1d() -> Vec<Known<Kind>> {
    let of_a_string = entries_the_tables_refuse(&STRING_AS_1D, |fields| {
        fields.len() == 5 && fields[1] == "-" && fields[2] == "String"
    });
    let of_any = entries_the_tables_refuse(&STRING_AS_1D, |_| true);
    let said = [
        "tables of Polars at Execution: conversion from `str`",
        "tables of Polars at Execution: cannot unpack series of type `str`",
        "tables of Polars at Execution: casting from Utf",
    ];
    vec![
        Known::new(
            Kind::WalkRefusesOnly,
            methods(
                "method",
                &of_a_string.iter().map(String::as_str).collect::<Vec<_>>(),
            )
            .is("class", "String"),
            "the tables were measured with the string 1d, which is not numeric, and Polars casts a \
             numeric string, or a null of `String`, where the walk keeps the refusal of the \
             tables (#226); the line names each call that the committed tables refuse on a String \
             column with that message",
        )
        .saying_one_of(&said)
        .shared(),
        Known::new(
            Kind::WalkRefusesOnly,
            methods(
                "predicate",
                &of_any.iter().map(String::as_str).collect::<Vec<_>>(),
            ),
            "the tables were measured with the string 1d, which is not numeric, and Polars casts a \
             numeric string, or a null of `String`, where the walk keeps the refusal of the \
             tables (#226); the line names each call that the committed tables refuse with that \
             message, in a predicate",
        )
        .saying_one_of(&said)
        .shared(),
    ]
}

/// A Boolean, a string, or a null of the dtype `Null` beside a numeric literal without an explicit
/// dtype.
fn known_a_literal_without_dtype_beside_booleans_strings_and_nulls() -> Vec<Known<Kind>> {
    let said = [
        "is not supported Hint: cast the Boolean",
        "`bitand` operation not supported for dtype `null`",
        "cannot compare string with numeric",
    ];
    let calls = entries_the_tables_refuse(&said, |_| true);
    let calls: Vec<&str> = calls.iter().map(String::as_str).collect();
    ["form", "predicate"]
        .map(|axis| {
            let pattern = methods(axis, &calls);
            Known::new(
                Kind::PolarsRefusesOnly,
                if axis == "form" {
                    pattern.is("class", "Null")
                } else {
                    pattern
                },
                "Polars refuses a numeric literal without an explicit dtype in a bitwise \
                 operation with a Boolean or a null of the dtype `Null`, or compared with a \
                 string, which the walk leaves to the tables (#227); the line names each call that \
                 the committed tables refuse with these words",
            )
            .saying_one_of(&said)
            .shared()
        })
        .into()
}

// ---------------------------------------------------------------------------
// Keys

/// A form of a key: a named shape, or the column followed by a call of the catalogue.
#[derive(Clone)]
pub(super) enum KeyForm {
    Column,
    Named,
    NamedTwice,
    Literal,
    TheColumnAndN,
    TheColumnTwice,
    Head(i64),
    HeadTwoAndN,
    FilterByN,
    WindowByN,
    Called(&'static Entry),
    CalledAndN(&'static Entry),
}

pub(super) fn key_forms() -> Choices<KeyForm> {
    let calls = axes::entries("form", Applies::Expression);
    let mut axis = Choices::of(
        "form",
        [
            ("column", KeyForm::Column),
            ("named", KeyForm::Named),
            ("named, a name given twice", KeyForm::NamedTwice),
            ("literal", KeyForm::Literal),
            ("the column and n", KeyForm::TheColumnAndN),
            ("the column twice", KeyForm::TheColumnTwice),
            ("head(1)", KeyForm::Head(1)),
            ("head(2)", KeyForm::Head(2)),
            ("head(2) and n, two keys", KeyForm::HeadTwoAndN),
            ("filter(n > 1)", KeyForm::FilterByN),
            ("over(partition_by=n)", KeyForm::WindowByN),
        ],
    );
    for (label, entry) in calls.iter() {
        axis = axis.with(label, KeyForm::Called(entry)).with(
            format!("{label} and n, two keys"),
            KeyForm::CalledAndN(entry),
        );
    }
    axes::calls_of_run(axis, |form| match form {
        KeyForm::Called(entry) => Some(("call alone", *entry)),
        KeyForm::CalledAndN(entry) => Some(("call and n", *entry)),
        _ => None,
    })
}

#[derive(Default)]
pub(super) struct Key {
    pub(super) column: Option<Column>,
    pub(super) form: Option<KeyForm>,
    pub(super) order: Option<bool>,
}

pub(super) fn key_case(point: &Key) -> Result<Case, String> {
    let held = point.column.as_ref().ok_or("no column")?;
    let name = held.name.as_str();
    let mut arguments = match point.form.as_ref().ok_or("no form")? {
        KeyForm::Column => by(vec![column(name)]),
        KeyForm::Named => json!({ "named_by": named(vec![("key", column(name))]) }),
        KeyForm::NamedTwice => {
            json!({ "named_by": named(vec![("key", column(name)), ("key", column("n"))]) })
        }
        KeyForm::Literal => by(vec![Written::Integer(1).expression(None)]),
        KeyForm::TheColumnAndN => by(vec![column(name), column("n")]),
        KeyForm::TheColumnTwice => by(vec![column(name), column(name)]),
        KeyForm::Head(count) => by(vec![column_then(name, vec![head(*count)])]),
        KeyForm::HeadTwoAndN => by(vec![column_then(name, vec![head(2)]), column("n")]),
        KeyForm::FilterByN => {
            let predicate = column_then(
                "n",
                vec![call("Expr.gt", json!({ "other": integer_literal(1) }))],
            );
            by(vec![column_then(
                name,
                vec![call(
                    "Expr.filter",
                    json!({ "predicates": many(vec![predicate]) }),
                )],
            )])
        }
        KeyForm::WindowByN => by(vec![column_then(
            name,
            vec![call(
                "Expr.over",
                json!({ "partition_by": many(vec![column("n")]) }),
            )],
        )]),
        KeyForm::Called(entry) => by(vec![column_then(name, vec![called(entry, held)?])]),
        KeyForm::CalledAndN(entry) => by(vec![
            column_then(name, vec![called(entry, held)?]),
            column("n"),
        ]),
    };
    if let Some(keep) = point.order {
        arguments["maintain_order"] = json!({ "boolean": keep });
    }
    Case::of_grouping(
        arguments,
        vec![len()],
        World::get().frame().clone(),
        Connections::new(),
    )
}

fn maintain_order() -> Choices<Option<bool>> {
    Choices::of(
        "maintain_order",
        [
            ("default", None),
            ("true", Some(true)),
            ("false", Some(false)),
        ],
    )
}

fn keys_verdicts() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Key>::new("group-keys")
        .axis(classes(), |point, column| {
            point.column = Some(column.clone())
        })
        .axis(key_forms(), |point, form| point.form = Some(form.clone()))
        .axis(maintain_order(), |point, order| point.order = *order)
        .judge(|point| question.judge(key_case(point)))
}

pub(super) fn keys_known() -> Vec<Known<Kind>> {
    let mut known = vec![
        known_a_literal_without_dtype_beside_a_nested_dtype("class"),
        known_elements_not_measured(),
        known_reverse_of_non_numeric_arrays("form"),
        known_a_duration_window_beside_an_integer_key("form"),
        known_a_float_key("form"),
        known_a_key_without_dtype_beside_an_ewm_by_method("form"),
        known_a_key_without_dtype_beside_interpolate_by("form"),
        known_cast_target_the_document_cannot_write("form"),
        super::interpolate::known_of_a_group(Pattern::new().one_of(
            "form",
            ["Expr.interpolate", "Expr.interpolate and n, two keys"],
        )),
        super::business_days::a_date_that_is_no_business_day(
            Kind::PolarsRefusesOnly,
            methods("form", &["Expr.dt.add_business_days"]).is("class", "Date"),
        ),
        Known::new(
            Kind::PolarsRefusesOnly,
            methods("form", &["Expr.str.to_date"]).is("class", "String"),
            "a date parsed from a string with no format has Polars infer the format from the rows, \
             which hold no date in the world's column of strings: decided by the data, which the \
             walk cannot tell",
        )
        .saying("could not find an appropriate format to parse dates"),
        Known::new(
            Kind::WalkRefusesOnly,
            methods("form", &["Expr.kurtosis", "Expr.skew"]).is("class", "String"),
            "the tables measured these statistics on strings that are not numeric; Polars \
             casts the numeric strings in the world's column at execution (#226)",
        )
        .saying("tables of Polars at Execution: conversion from `str` to `f64`"),
        Known::new(
            Kind::PolarsRefusesOnly,
            methods("form", &["Expr.dt.strftime"]).is("class", "Duration(us)"),
            "the filler supplies the format a. Polars accepts only iso and polars as duration \
             formats, which the walk does not enforce (#259)",
        )
        .saying("not supported for Duration type (expected one of 'iso' or 'polars')"),
        Known::new(
            Kind::BuildRefusesOnly,
            Pattern::new().contains_one_of("form", ["Expr.over"]),
            "over needs one of partition_by and order_by, which the catalogue marks neither of as \
             needed and refuses when it builds the step; the walk allows it (#259)",
        )
        .saying("At least one of `partition_by` and `order_by`"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().contains_one_of("form", ["and n, two keys"]),
            "the walk cannot know how many values a key that gives some of them gives, which the \
             data decide, and refuses it beside a key of the rows; Polars allows it by chance of \
             this table (the limit of a count the data decide)",
        )
        .saying("rule values-meet-in-count"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("form", "filter(n > 1)")
                .is("maintain_order", "true"),
            "Polars groups the one value retained by this filter. The walk refuses a \
             data-dependent key count where the order is kept",
        )
        .saying("kept-order-needs-keys-of-the-rows"),
        Known::new(
            Kind::PolarsRefusesOnly,
            methods("form", &["Expr.append"]),
            "the other values of an append are a numeric literal without an explicit dtype, for \
             which Polars finds no supertype with a date, a datetime, a time, a duration or a \
             nested column, and the walk gives such a literal no class to take that supertype \
             with, so it allows it (#227)",
        )
        .saying_one_of(&[
            "invalid or ambiguous dtypes",
            "is incompatible with expected type",
        ]),
        Known::new(
            Kind::PolarsRefusesOnly,
            methods("form", &["Expr.append"]).one_of("class", ["Decimal(10, 2)", "Null"]),
            "the other values of an append are a numeric literal without an explicit dtype, whose \
             dtype the walk does not know beside a decimal or a null, so it cannot count the \
             values of the key, which are one more than the rows, as it does beside the other \
             classes, and Polars refuses a key that is not as long as the table where the order is \
             kept or beside another key (#227)",
        )
        .saying("zip node received non-equal length inputs"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("maintain_order", "true"),
            "the walk cannot know how many values a key gives where the data decide it, a filter, \
             the values that differ and the like, so where the order is kept it refuses it by \
             design, and Polars allows it by chance of this table, whose rows give such a key a \
             scalar, which it broadcasts, or as many values as the rows",
        )
        .saying("kept-order-needs-keys-of-the-rows"),
    ];
    known.extend(known_keys_of_categories_and_of_strings());
    known.extend(known_measured_in_a_select());
    known.extend(known_a_literal_without_dtype_beside_booleans_strings_and_nulls());
    known.extend(known_group_arguments("form"));
    known.extend(known_numeric_arguments("form"));
    known.extend(known_nested_values("form"));
    // An outcome of a release build alone: a build with debug assertions fails the check of the
    // key's dtype first, which the line of `known_nested_values` for `list.concat` says.
    if cfg!(not(debug_assertions)) {
        known.push(
            Known::new(
                Kind::PolarsPanicked,
                Pattern::new()
                    .contains_one_of("form", ["list.concat"])
                    .one_of(
                        "class",
                        [
                            "Date",
                            "Time",
                            "Datetime(us)",
                            "Datetime(us, UTC)",
                            "Duration(us)",
                            "List(Date)",
                            "List(Time)",
                            "List(Datetime(us))",
                            "List(Datetime(us, UTC))",
                            "List(Duration(us))",
                        ],
                    ),
                "`concat` of a column of `Date`, `Time`, `Datetime` or `Duration`, or of lists of \
                 one of them, and a numeric literal without an explicit dtype is lists of Unknown \
                 at schema resolution, and as the key of a group by the streaming engine, which \
                 Polars picks for the query, encodes the rows of the key by that dtype and panics, \
                 \"Unsupported in row encoding\", in \
                 `polars-core/src/chunked_array/ops/row_encode.rs`, where the in-memory engine \
                 groups by the key; a build with debug assertions fails the check of the resolved \
                 schema's dtype in `hash_keys.rs` before it (a Polars bug candidate, #292)",
            )
            .saying("Unsupported in row encoding"),
        );
    }
    known
}

/// The calls of the list and array methods that take a value, which a grid of a call that is given
/// what [`axes::filler`] gives its parameters gives a step of zero and a width of one, which the
/// lists the world holds do not all have: the data decide both.
fn known_nested_values(axis: &'static str) -> Vec<Known<Kind>> {
    let mut known = vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().contains_one_of(axis, ["list.gather_every"]),
            "the filler gives a count it does not vary the value 0, which is a step of zero for \
             `gather_every`: Polars refuses it at execution, as the data decide, like the index of \
             `gather`",
        )
        .saying("cannot perform gather every")
        .shared(),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().contains_one_of(axis, ["list.to_array"]),
            "the filler gives the width 1, which not every list the world holds has: the data \
             decide it, as they do for the index of `gather`",
        )
        .saying("not all elements have the specified width")
        .shared(),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().contains_one_of(axis, ["list.concat"]),
            "`concat` is given a numeric literal without an explicit dtype, whose dtype the walk \
             leaves not known, and so does not see that the list it gives is no `Boolean` for the \
             predicate of a `having` (#227)",
        )
        .saying("cannot cast List type")
        .shared(),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .contains_one_of(axis, ["list.concat"])
                .is("class", "List(Binary)"),
            "`concat` of lists of `Binary` is given a numeric literal without an explicit dtype, \
             whose dtype the walk leaves not known, so it does not see that Polars finds no \
             supertype of the two (#227)",
        )
        .saying("failed to determine supertype of binary and")
        .shared(),
    ];
    // Checks of the debug build alone: a release build does not make them, and the reason of each
    // line says what it does instead.
    if cfg!(debug_assertions) {
        known.extend([
            Known::new(
                Kind::PolarsPanicked,
                Pattern::new().contains_one_of(axis, ["list.diff"]),
                "`diff` of a column of lists that are all null, as one chunk of the table's rows \
                 can be, gives lists of Null where the schema says lists of the inner dtype, and a \
                 key made of it fails Polars' own check of the resolved schema's dtype, a \
                 `debug_assert!` in `polars-expr/src/hash_keys.rs`, which fires only in a build \
                 with debug assertions, as this one is, and a release build does not check, so \
                 that the step runs: the data decide it, as the rows of a pivot's aggregate do",
            )
            .saying("df.columns().iter().zip(self.schema.iter_values())")
            .shared(),
            Known::new(
                Kind::PolarsPanicked,
                Pattern::new().contains_one_of(axis, ["list.concat"]),
                "at schema resolution, `concat` of a column and a numeric literal without an \
                 explicit dtype has the column's own inner dtype for `Int8`, `Int16`, `UInt8`, \
                 `UInt16`, `UInt32`, `UInt64`, `UInt128`, `Float16` and `Float32`, and for lists \
                 of them, where the result of execution holds the supertype with the literal's, \
                 `Int32`, `Int64`, `Int128` or `Float64`; at schema resolution it also has lists \
                 of Unknown for `Date`, `Time`, `Datetime` and `Duration`, and for lists of them: \
                 a key made of it fails Polars' own check of the resolved schema's dtype, the \
                 `debug_assert!` of `polars-expr/src/hash_keys.rs`, which fires only in a build \
                 with debug assertions, as this one is, and a release build does not check, so \
                 that the step runs on the engine the grid asks, the streaming engine that Polars \
                 picks for the query, except for the temporal classes, where the streaming engine \
                 panics in the row encoding of the key, \"Unsupported in row encoding\" (a Polars \
                 bug candidate, #292)",
            )
            .saying("df.columns().iter().zip(self.schema.iter_values())")
            .shared(),
        ]);
    }
    known
}

#[test]
fn a_key_of_every_class_in_every_form_is_what_polars_says() {
    keys_verdicts().assert_agree(&keys_known(), 3_000);
}

// ---------------------------------------------------------------------------
// Aggregates

#[derive(Default)]
pub(super) struct Aggregated {
    pub(super) column: Option<Column>,
    pub(super) entry: Option<&'static Entry>,
    pub(super) named: bool,
}

pub(super) fn aggregate_case(point: &Aggregated) -> Result<Case, String> {
    let held = point.column.as_ref().ok_or("no column")?;
    let entry = point.entry.ok_or("no entry")?;
    let aggregate = column_then(&held.name, vec![called(entry, held)?]);
    let aggs = if point.named {
        json!({ "named_aggs": named(vec![("out", aggregate)]) })
    } else {
        json!({ "aggs": many(vec![aggregate]) })
    };
    Case::of_grouping(
        by(vec![column("n")]),
        vec![call("LazyGroupBy.agg", aggs)],
        World::get().frame().clone(),
        Connections::new(),
    )
}

fn aggregates_verdicts() -> Verdicts<Outcome> {
    let question = question().with_dtypes();
    Grid::<Aggregated>::new("group-aggregates")
        .axis(axes::aggregates("method"), |point, entry| {
            point.entry = Some(entry)
        })
        .axis(classes(), |point, column| {
            point.column = Some(column.clone())
        })
        .axis(
            Choices::of("given", [("by position", false), ("by name", true)]),
            |point, named| point.named = *named,
        )
        .judge(|point| question.judge(aggregate_case(point)))
}

#[test]
fn every_aggregate_over_every_class_is_what_polars_says_in_agg() {
    aggregates_verdicts().assert_agree(&aggregates_known(), 1_000);
}

/// The lines of the grid of the aggregates.
pub(super) fn aggregates_known() -> Vec<Known<Kind>> {
    let mut known = vec![
        known_elements_not_measured(),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("method", "Expr.gather"),
            "an index the grid gives is past the values of a group that holds too few, which the \
             data decide",
        )
        .saying("out of bounds"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("method", "Expr.gather"),
            "gather requires an integer dtype even for an index of 1.0; the walk allows the \
             floating-point literal (#259)",
        )
        .saying("expected: integer type"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("method", "Expr.item"),
            "a group holds as many values as its rows, which the walk leaves to Polars: Polars \
             refuses `item` of a group that holds none or more than one value at execution",
        )
        .saying("aggregation 'item' expected a single value, got"),
    ];
    known.extend(known_measured_in_a_select());
    known.extend(known_strings_measured_as_1d());
    known.extend(super::by_and_bounds::known_in_the_grids_of_every_method(
        "method",
    ));
    known
}

// ---------------------------------------------------------------------------
// What does not aggregate

/// What follows the column: no call, a call that does not aggregate, and the first value before or
/// after one.
#[derive(Clone)]
pub(super) enum Listed {
    TheColumn,
    Alone(&'static Entry),
    FirstThen(&'static Entry),
    ThenFirst(&'static Entry),
    HeadOne,
    ShiftOne,
    FirstThenHeadOne,
    SortHeadFirst,
    CountNonNull,
}

pub(super) fn listed_forms() -> Choices<Listed> {
    let calls = axes::not_aggregating("then", Representative::Int64);
    let mut axis = Choices::of(
        "then",
        [
            ("the column", Listed::TheColumn),
            ("head(1)", Listed::HeadOne),
            ("shift(1)", Listed::ShiftOne),
            ("first, head(1)", Listed::FirstThenHeadOne),
            ("sort, head(1), first", Listed::SortHeadFirst),
            ("is_null, not_, sum", Listed::CountNonNull),
        ],
    );
    for (label, entry) in calls.iter() {
        axis = axis
            .with(label, Listed::Alone(entry))
            .with(format!("Expr.first, {label}"), Listed::FirstThen(entry))
            .with(format!("{label}, Expr.first"), Listed::ThenFirst(entry));
    }
    axes::calls_of_run(axis, |form| match form {
        Listed::Alone(entry) => Some(("call alone", *entry)),
        Listed::FirstThen(entry) => Some(("first then call", *entry)),
        Listed::ThenFirst(entry) => Some(("call then first", *entry)),
        Listed::TheColumn
        | Listed::HeadOne
        | Listed::ShiftOne
        | Listed::FirstThenHeadOne
        | Listed::SortHeadFirst
        | Listed::CountNonNull => None,
    })
}

#[derive(Default)]
pub(super) struct Listing {
    pub(super) column: Option<Column>,
    pub(super) then: Option<Listed>,
}

pub(super) fn listed_case(point: &Listing) -> Result<Case, String> {
    let held = point.column.as_ref().ok_or("no column")?;
    let first = || call("Expr.first", json!({}));
    let methods = match point.then.as_ref().ok_or("no methods")? {
        Listed::TheColumn => Vec::new(),
        Listed::Alone(entry) => vec![called(entry, held)?],
        Listed::FirstThen(entry) => vec![first(), called(entry, held)?],
        Listed::ThenFirst(entry) => vec![called(entry, held)?, first()],
        Listed::HeadOne => vec![head(1)],
        Listed::ShiftOne => vec![call("Expr.shift", json!({ "n": integer_literal(1) }))],
        Listed::FirstThenHeadOne => vec![first(), head(1)],
        Listed::SortHeadFirst => vec![no_args("Expr.sort"), head(1), first()],
        Listed::CountNonNull => vec![
            no_args("Expr.is_null"),
            no_args("Expr.not_"),
            no_args("Expr.sum"),
        ],
    };
    Case::of_grouping(
        by(vec![column("n")]),
        vec![call(
            "LazyGroupBy.agg",
            json!({ "named_aggs": named(vec![("out", column_then(&held.name, methods))]) }),
        )],
        World::get().frame().clone(),
        Connections::new(),
    )
}

fn listed_verdicts() -> Verdicts<Outcome> {
    let question = question().with_dtypes();
    Grid::<Listing>::new("group-lists")
        .axis(classes(), |point, column| {
            point.column = Some(column.clone())
        })
        .axis(listed_forms(), |point, then| {
            point.then = Some(then.clone())
        })
        .judge(|point| question.judge(listed_case(point)))
}

#[test]
fn what_does_not_aggregate_in_agg_is_what_polars_says_and_gives_a_list_of_its_dtype() {
    listed_verdicts().assert_agree(&listed_known(), 300);
}

/// The lines of the grid of what does not aggregate.
pub(super) fn listed_known() -> Vec<Known<Kind>> {
    let mut known = vec![
        known_elements_not_measured(),
        known_a_literal_without_dtype_beside_a_nested_dtype("class"),
        known_reverse_of_non_numeric_arrays("then"),
        known_a_duration_window_beside_an_integer_key("then"),
        known_a_float_key("then"),
        known_a_key_without_dtype_beside_an_ewm_by_method("then"),
        Known::new(
            Kind::DtypeDiffers,
            Pattern::new().has_one_of("then", ["Expr.arg_unique"]),
            "the walk takes the indices of the first of each value as a scalar where it follows \
             one, which Polars gives as a list of them for each group (#244)",
        )
        .saying("Polars gives List("),
        Known::new(
            Kind::DtypeDiffers,
            Pattern::new().one_of(
                "then",
                [
                    "Expr.first, Expr.bottom_k",
                    "Expr.first, Expr.explode",
                    "Expr.first, Expr.gather_every",
                    "Expr.first, Expr.head",
                    "first, head(1)",
                    "Expr.first, Expr.limit",
                    "Expr.first, Expr.list.explode",
                    "Expr.first, Expr.mode",
                    "Expr.first, Expr.slice",
                    "Expr.first, Expr.tail",
                    "Expr.first, Expr.top_k",
                    "Expr.first, Expr.unique",
                    "Expr.first, Expr.unique_counts",
                ],
            ),
            "these methods can return a series even when applied to the first value; Polars gives \
             a list per group and the walk keeps a scalar dtype (#244)",
        )
        .saying("Polars gives List("),
        Known::new(
            Kind::DtypeDiffers,
            methods("then", &["Expr.search_sorted"]),
            "at the search_sorted method, Polars gives a list of insertion positions per group \
             even for a single search value; the walk gives a scalar index (#244)",
        )
        .saying("Polars gives List(UInt"),
    ];
    known.extend(known_measured_in_a_select());
    known.extend(known_group_arguments("then"));
    known.push(super::interpolate::known_of_a_group(Pattern::new().one_of(
        "then",
        [
            "Expr.interpolate",
            "Expr.first, Expr.interpolate",
            "Expr.interpolate, Expr.first",
        ],
    )));
    known.push(known_a_key_without_dtype_beside_interpolate_by("then"));
    known
}

// ---------------------------------------------------------------------------
// The finishing calls of a group by

#[derive(Default)]
pub(super) struct Shortcut {
    pub(super) column: Option<Column>,
    pub(super) entry: Option<&'static Entry>,
    pub(super) arguments: Value,
    pub(super) by_column: bool,
}

/// Exact pairs and explicit counts to retain at both scales.
fn shortcut_controls(entry: &str) -> Vec<(String, Value)> {
    match entry {
        "LazyGroupBy.quantile" => [
            (0.5, "nearest"),
            (0.0, "linear"),
            (1.0, "higher"),
            (0.25, "lower"),
            (0.75, "midpoint"),
            (0.5, "equiprobable"),
            (1.5, "nearest"),
            (-0.5, "linear"),
        ]
        .into_iter()
        .map(|(share, method)| {
            (
                format!("{share:?} {method}"),
                json!({ "quantile": { "float": share }, "interpolation": { "choice": method } }),
            )
        })
        .collect(),
        "LazyGroupBy.head" | "LazyGroupBy.tail" => [0, 1, 5]
            .into_iter()
            .map(|rows| (format!("n {rows}"), json!({ "n": integer(rows) })))
            .collect(),
        _ => Vec::new(),
    }
}

/// Every call that finishes a group by but `agg` and `having`, which the other grids cross, with
/// the catalogue settings and the fixed quantile and count controls.
pub(super) fn shortcuts() -> Choices<(&'static Entry, Value)> {
    let mut axis = Choices::new("shortcut");
    for (label, entry) in axes::entries("shortcut", Applies::Grouped).iter() {
        if matches!(label, "LazyGroupBy.agg" | "LazyGroupBy.having") {
            axis = axis.leave_out(label, "the grids of aggregates and of predicates cross it");
            continue;
        }
        let mut controls = shortcut_controls(label);
        match axes::settings(entry, None) {
            Ok(settings) => {
                for setting in settings {
                    let arrived = controls
                        .iter()
                        .position(|(_, arguments)| *arguments == setting.arguments);
                    let edge_group = if let Some(index) = arrived {
                        // Keep the catalogue label and keep this exact choice at quick scale.
                        controls.remove(index);
                        None
                    } else {
                        setting.edge_group
                    };
                    axis = axis.with(
                        format!("{label} {}", setting.label),
                        (*entry, setting.arguments, edge_group),
                    );
                }
            }
            Err(why) => axis = axis.leave_out(label, why),
        }
        for (name, arguments) in controls {
            axis = axis.with(format!("{label} {name}"), (*entry, arguments, None));
        }
    }
    axis.one_of_each(
        Scale::of_run(),
        "call and parameter, one numeric edge in four",
        |label, (entry, _, edge_group)| match edge_group {
            Some((parameter, group)) => Ok((entry.id().as_str(), *parameter, *group)),
            None => Err(label.to_owned()),
        },
    )
    .map(|(entry, arguments, _)| (entry, arguments))
}

pub(super) fn shortcut_case(point: &Shortcut) -> Result<Case, String> {
    let held = point.column.as_ref().ok_or("no column")?;
    let key = if point.by_column {
        column(&held.name)
    } else {
        column("n")
    };
    Case::of_grouping(
        by(vec![key]),
        vec![call(
            point.entry.ok_or("no entry")?.id().as_str(),
            point.arguments.clone(),
        )],
        World::get().of(&[&held.label]),
        Connections::new(),
    )
}

fn shortcuts_verdicts() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Shortcut>::new("group-shortcuts")
        .axis(shortcuts(), |point, (entry, arguments)| {
            point.entry = Some(entry);
            point.arguments = arguments.clone();
        })
        .axis(classes(), |point, column| {
            point.column = Some(column.clone())
        })
        .axis(
            Choices::of("grouped by", [("n", false), ("the column", true)]),
            |point, by_column| point.by_column = *by_column,
        )
        .judge(|point| question.judge(shortcut_case(point)))
}

pub(super) fn shortcuts_known() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::BuildRefusesOnly,
            Pattern::new().contains_one_of("shortcut", ["head n -", "tail n -"]),
            "the catalogue holds an integer literal to the range the parameter of Python's binding \
             takes, a negative count of rows, and refuses one outside it when it builds the step, \
             as Python does; the walk reads no literal's value (#259)",
        )
        .saying("takes an integer `"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().starts("shortcut", "LazyGroupBy.quantile"),
            "Polars refuses a share outside 0 to 1 as it builds the step. The walk does not read \
             the value of a share, so execution gives the refusal. #224 tracks the values that no \
             table holds",
        )
        .saying("should be between")
        .shared(),
    ]
}

#[test]
fn every_finishing_call_with_every_option_over_every_class_is_what_polars_says() {
    shortcuts_verdicts().assert_agree(&shortcuts_known(), 1_000);
}

// ---------------------------------------------------------------------------
// Predicates of `having`

/// A predicate of a group: the receiver, and the call that follows it.
#[derive(Clone)]
pub(super) enum Receiver {
    TheColumn,
    TheFirst,
    Null(Representative),
    Literal(Representative),
}

#[derive(Clone)]
pub(super) struct DerivedPredicate {
    receiver: Receiver,
    then: Option<&'static Entry>,
}

pub(super) type PredicateBuilder = fn(&Column) -> Value;

#[derive(Clone)]
pub(super) enum Predicate {
    Derived(DerivedPredicate),
    Named(PredicateBuilder),
}

fn derived_predicates() -> Choices<DerivedPredicate> {
    let calls = axes::entries("predicate", Applies::Expression);
    let mut receivers = vec![
        ("the values".to_owned(), Receiver::TheColumn),
        ("the first".to_owned(), Receiver::TheFirst),
    ];
    for class in Representative::MEASURED {
        if literals::null_of(class).is_some() {
            receivers.push((format!("a null of {}", class.name()), Receiver::Null(class)));
        }
        if literals::one_of(class).is_some() {
            receivers.push((
                format!("a literal of {}", class.name()),
                Receiver::Literal(class),
            ));
        }
    }
    let mut axis = Choices::new("predicate");
    for (receiver_label, receiver) in receivers {
        axis = axis.with(
            receiver_label.clone(),
            DerivedPredicate {
                receiver: receiver.clone(),
                then: None,
            },
        );
        for (label, entry) in calls.iter() {
            axis = axis.with(
                format!("{receiver_label}, {label}"),
                DerivedPredicate {
                    receiver: receiver.clone(),
                    then: Some(entry),
                },
            );
        }
    }
    axis
}

fn condition(predicate: Value, statement: Value, otherwise: Option<Value>) -> Value {
    let mut methods = vec![call("When.then", json!({ "statement": statement }))];
    if let Some(statement) = otherwise {
        methods.push(call("Then.otherwise", json!({ "statement": statement })));
    }
    expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![predicate]) }),
        ),
        methods,
    )
}

fn no_args(entry: &str) -> Value {
    call(entry, json!({}))
}

fn head(count: i64) -> Value {
    call("Expr.head", json!({ "n": integer_literal(count) }))
}

fn null_list() -> Value {
    Written::Null.expression(Some("List(Int64)"))
}

pub(super) fn predicates() -> Choices<Predicate> {
    // These controls fix optional values, literal spellings and expression shapes the
    // derived axis does not supply. Keep them at both scales.
    let named: &[(&str, PredicateBuilder)] = &[
        ("all null", |held| {
            column_then(
                &held.name,
                vec![no_args("Expr.is_null"), no_args("Expr.all")],
            )
        }),
        ("head 1", |held| column_then(&held.name, vec![head(1)])),
        ("len above 1", |held| {
            column_then(
                &held.name,
                vec![
                    no_args("Expr.len"),
                    call("Expr.gt", json!({ "other": integer_literal(1) })),
                ],
            )
        }),
        ("literal 1", |_| integer_literal(1)),
        ("literal string", |_| string_literal("a")),
        ("sorted, then is null", |held| {
            column_then(
                &held.name,
                vec![no_args("Expr.sort"), no_args("Expr.is_null")],
            )
        }),
        ("first then drop_nulls", |held| {
            column_then(
                &held.name,
                vec![no_args("Expr.first"), no_args("Expr.drop_nulls")],
            )
        }),
        ("first then head 1", |held| {
            column_then(&held.name, vec![no_args("Expr.first"), head(1)])
        }),
        ("literal null then drop_nulls", |_| {
            then(Written::Null.expression(None), [no_args("Expr.drop_nulls")])
        }),
        ("a condition of a scalar twice", |held| {
            let boolean = || Written::Boolean(true).expression(None);
            let predicate = column_then(&held.name, vec![no_args("Expr.is_null")]);
            condition(predicate, boolean(), Some(boolean()))
        }),
        ("a condition that gives the first", |held| {
            let first = || column_then(&held.name, vec![no_args("Expr.first")]);
            let predicate = then(first(), [no_args("Expr.is_not_null")]);
            condition(predicate, first(), None)
        }),
        ("a condition that gives a null of dates", |held| {
            let predicate = column_then(
                &held.name,
                vec![no_args("Expr.first"), no_args("Expr.is_null")],
            );
            condition(predicate, Written::Null.expression(Some("Date")), None)
        }),
        ("a null of lists", |_| null_list()),
        ("a null of lists, Expr.last", |_| {
            then(null_list(), [no_args("Expr.last")])
        }),
        ("a null of lists, Expr.reverse", |_| {
            then(null_list(), [no_args("Expr.reverse")])
        }),
        ("a null of dates, head 1", |_| {
            then(Written::Null.expression(Some("Date")), [head(1)])
        }),
        ("a null of lists, Expr.approx_quantile", |_| {
            then(
                null_list(),
                [call(
                    "Expr.approx_quantile",
                    json!({ "quantile": float_literal(0.5) }),
                )],
            )
        }),
        ("a condition of nulls of lists, with an otherwise", |held| {
            let predicate = column_then(
                &held.name,
                vec![no_args("Expr.first"), no_args("Expr.is_not_null")],
            );
            condition(predicate, null_list(), Some(null_list()))
        }),
        ("a date made with a null day, Expr.max", |_| {
            expression_from(
                call(
                    "polars.date",
                    json!({ "year": integer_literal(2000), "month": integer_literal(1), "day": Written::Null.expression(None) }),
                ),
                vec![no_args("Expr.max")],
            )
        }),
        ("a null of lists, Expr.nan_max", |_| {
            then(null_list(), [no_args("Expr.nan_max")])
        }),
    ];
    let axis = named.iter().fold(
        derived_predicates().map(Predicate::Derived),
        |axis, &(label, build)| axis.with(label, Predicate::Named(build)),
    );
    axis.one_of_each(
        Scale::of_run(),
        "receiver form and class dtype group, and call family and table behaviour (all named forms \
         kept)",
        |label, predicate| match predicate {
            Predicate::Named(_) => Err(label.to_owned()),
            Predicate::Derived(predicate) => {
                let receiver = match predicate.receiver {
                    Receiver::TheColumn => ("the values", ""),
                    Receiver::TheFirst => ("the first", ""),
                    Receiver::Null(class) => ("null", axes::dtype_group_of_run(class)),
                    Receiver::Literal(class) => ("literal", axes::dtype_group_of_run(class)),
                };
                Ok((receiver, predicate.then.map(axes::behaviour)))
            }
        },
    )
}

#[derive(Default)]
pub(super) struct Predicated {
    pub(super) column: Option<Column>,
    pub(super) predicate: Option<Predicate>,
    pub(super) count: usize,
}

fn derived_predicate_value(held: &Column, predicate: &DerivedPredicate) -> Result<Value, String> {
    // Polars looks a null literal without an explicit dtype up in what it is given for ever.
    if matches!(
        predicate.receiver,
        Receiver::Null(Representative::Null) | Receiver::Literal(Representative::Null)
    ) && predicate
        .then
        .is_some_and(|entry| entry.id().as_str() == "Expr.is_in")
    {
        return Err(
            "Polars never ends on a null literal without an explicit dtype looked up in a value"
                .to_owned(),
        );
    }
    let receiver = match &predicate.receiver {
        Receiver::TheColumn => column(&held.name),
        Receiver::TheFirst => column_then(&held.name, vec![call("Expr.first", json!({}))]),
        Receiver::Null(class) => literals::null_of(*class).ok_or("no null")?.expression(),
        Receiver::Literal(class) => literals::one_of(*class).ok_or("no literal")?.expression(),
    };
    let Some(entry) = predicate.then else {
        return Ok(receiver);
    };
    // The operand of a `bin` method has the dtype of what the method follows, which for a null
    // and a literal of `Binary` is not the column's.
    let followed = match predicate.receiver {
        Receiver::Null(Representative::Binary) | Receiver::Literal(Representative::Binary)
            if entry.id().as_str().starts_with("Expr.bin.") =>
        {
            World::get().column(Representative::Binary.name())
        }
        _ => held,
    };
    Ok(then(receiver, [called(entry, followed)?]))
}

pub(super) fn predicate_case(point: &Predicated) -> Result<Case, String> {
    let held = point.column.as_ref().ok_or("no column")?;
    let value = match point.predicate.as_ref().ok_or("no predicate")? {
        Predicate::Derived(predicate) => derived_predicate_value(held, predicate)?,
        Predicate::Named(build) => build(held),
    };
    having_case(vec![value; point.count])
}

fn having_case(predicates: Vec<Value>) -> Result<Case, String> {
    Case::of_grouping(
        by(vec![column("n")]),
        vec![
            call(
                "LazyGroupBy.having",
                json!({ "predicates": many(predicates) }),
            ),
            len(),
        ],
        World::get().frame().clone(),
        Connections::new(),
    )
}

#[test]
fn a_having_without_predicates_is_what_polars_says() {
    let question = question();
    Grid::<()>::new("group-empty-having")
        .judge(|_| question.judge(having_case(Vec::new())))
        .assert_agree(&[], 1);
}

fn predicates_verdicts() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Predicated>::new("group-predicates")
        .axis(classes(), |point, column| {
            point.column = Some(column.clone())
        })
        .axis(predicates(), |point, predicate| {
            point.predicate = Some(predicate.clone());
        })
        .axis(
            Choices::of("predicates", [("one", 1_usize), ("two", 2)]),
            |point, count| point.count = *count,
        )
        .judge(|point| question.judge(predicate_case(point)))
}

pub(super) fn predicates_known() -> Vec<Known<Kind>> {
    let one = Pattern::new().is("predicates", "one");
    let mut known = vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            methods("predicate", &["Expr.str.json_decode"])
                .starts("predicate", "a literal of String")
                .one_of("class", ["Boolean", "Null"]),
            "the literal string holds a JSON integer, which Polars refuses at execution as a \
             `Boolean` or a `Null`, the dtype `json_decode` is given here: the walk reads no value, \
             so the data decide it",
        )
        .saying("error deserializing JSON: error deserializing value"),
        known_a_literal_without_dtype_beside_a_nested_dtype("class"),
        known_elements_not_measured(),
        known_cast_target_the_document_cannot_write("predicate"),
        known_a_duration_window_beside_an_integer_key("predicate"),
        known_a_float_key("predicate"),
        known_a_key_without_dtype_beside_an_ewm_by_method("predicate"),
        known_a_key_without_dtype_beside_interpolate_by("predicate"),
        super::interpolate::known_of_a_group(Pattern::new().one_of(
            "predicate",
            ["the first, Expr.interpolate", "the values, Expr.interpolate"],
        )),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().has_one_of("predicate", ["Expr.cumulative_eval"]),
            "the harness holds the cell back: `cumulative_eval` of a literal or of a value that a \
             group reduces to one is not asked of Polars in a group, where a call that reads it can \
             read past the end of a buffer (#612)",
        )
        .saying("once for each element"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().starts("predicate", "a null of"),
            "Polars can cast an all-null result to Boolean; the walk loses the known null \
             through some calls, including fills (#257)",
        )
        .saying("rule having-casts-to-boolean"),
        Known::new(
            Kind::WalkRefusesOnly,
            one.clone(),
            "Polars can cast an all-null result to Boolean; the walk cannot infer an all-null \
             result from the input values and the call (#257)",
        )
        .saying("rule having-casts-to-boolean"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("predicates", "two"),
            "Polars combines two predicates as Booleans and refuses non-Boolean results; the \
             walk lets each through the checks for a single predicate (#257)",
        )
        .saying("filter predicate must be of type `Boolean`"),
        Known::new(
            Kind::PolarsRefusesOnly,
            one.clone().one_of(
                "predicate",
                [
                    "the first, Expr.add",
                    "the first, Expr.floordiv",
                    "the first, Expr.gather",
                    "the first, Expr.mod",
                    "the first, Expr.mul",
                    "the first, Expr.sort_by",
                    "the first, Expr.sub",
                    "the first, Expr.truediv",
                    "the values, Expr.add",
                    "the values, Expr.clip",
                    "the values, Expr.dt.combine",
                    "the values, Expr.eq",
                    "the values, Expr.eq_missing",
                    "the values, Expr.fill_nan",
                    "the values, Expr.fill_null",
                    "the values, Expr.floordiv",
                    "the values, Expr.gather",
                    "the values, Expr.ge",
                    "the values, Expr.gt",
                    "the values, Expr.is_between",
                    "the values, Expr.is_close",
                    "the values, Expr.le",
                    "the values, Expr.lt",
                    "the values, Expr.mod",
                    "the values, Expr.mul",
                    "the values, Expr.ne",
                    "the values, Expr.ne_missing",
                    "the values, Expr.replace",
                    "the values, Expr.sort_by",
                    "the values, Expr.sub",
                    "the values, Expr.truediv",
                ],
            ),
            "Polars needs one Boolean per group. It refuses a series wrapped as a group list or a \
             scalar that holds a list or an array. The walk lets these results through (#257)",
        )
        .saying_one_of(&["cannot cast List type", "cannot cast Array type"]),
        Known::new(
            Kind::PolarsRefusesOnly,
            methods("predicate", &["Expr.append"]).is("predicates", "one"),
            "append gives the values of a group followed by the values it is given, a list for \
             each group, which Polars cannot cast to the Boolean that having needs, or it refuses \
             first where they are not of one dtype in a group. The walk lets these results \
             through (#257)",
        )
        .saying_one_of(&[
            "cannot cast List type",
            "is incompatible with expected type",
        ]),
        Known::new(
            Kind::PolarsRefusesOnly,
            methods("predicate", &["Expr.search_sorted"]).is("predicates", "one"),
            "search_sorted produces a list of unsigned index values for each group. Polars \
             cannot cast that list to the Boolean that having needs (#257)",
        )
        .saying("cannot cast List type (inner: 'UInt32', to: 'Boolean')"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("class", "Decimal(10, 2)")
                .is("predicate", "the values, Expr.x_log_y")
                .is("predicates", "one"),
            "the logarithm of the values of a group of decimals beside the values is a list of \
             floats for each group, which Polars cannot cast to the Boolean that having needs. The \
             walk lets the values of a group of decimals through as a predicate, as it does for the \
             calls of the line above, where it refuses those of a group of integers or floats: it \
             does not judge a having's predicate as Polars does (#257)",
        )
        .saying("cannot cast List type (inner: 'Float64', to: 'Boolean')"),
        Known::new(
            Kind::PolarsRefusesOnly,
            one.clone(),
            "Polars cannot cast a non-null string, binary or temporal result of a single predicate \
             to a Boolean; the walk lets these results through (#257)",
        )
        .saying_one_of(&[
            "casting from Utf8View to Boolean not supported",
            "casting from BinaryView to Boolean not supported",
            "casting from Date to Boolean not supported",
            "casting from Datetime('μs') to Boolean not supported",
            "casting from Datetime('μs', 'UTC') to Boolean not supported",
            "casting from Duration('μs') to Boolean not supported",
            "casting from Time to Boolean not supported",
        ]),
        Known::new(
            Kind::PolarsRefusesOnly,
            methods("predicate", &["Expr.gather"]).is("predicates", "one"),
            "the grid gives gather an index of 1 where it has only one value to take from, \
             whether from the literal, the first value, or a one-row group",
        )
        .saying("gather indices are out of bounds"),
        Known::new(
            Kind::PolarsRefusesOnly,
            methods(
                "predicate",
                &[
                    "Expr.str.split",
                    "Expr.str.split_exact",
                    "Expr.str.splitn",
                    "Expr.str.strip_prefix",
                    "Expr.str.strip_suffix",
                ],
            )
            .is("predicates", "one"),
            "Polars needs a string as the separator or the prefix or suffix to strip; the walk \
             allows the numeric literal without an explicit dtype that the grid gives in these \
             cells (#252)",
        )
        .saying("invalid series dtype: expected `String`, got `"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of(
                "predicate",
                [
                    "a literal of String, Expr.add",
                    "a null of String, Expr.add",
                ],
            ),
            "Polars refuses adding a numeric literal without an explicit dtype to a string \
             literal, including a null of `String`; the walk allows it (#227)",
        )
        .saying_one_of(&[
            "arithmetic on dtypes str and dyn int is not allowed",
            "arithmetic on dtypes str and dyn float is not allowed",
        ]),
        Known::new(
            Kind::WalkRefusesOnly,
            one.clone().is("predicate", "a literal of Int128, Expr.neg"),
            "Polars can negate the scalar Int128 literal in the predicate even though the neg \
             kernel used by the tables for a column of Int128 rejects it (#252)",
        )
        .saying("tables of Polars at Execution: `neg` operation not supported for dtype `i128`"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("predicate", "a literal of Boolean, Expr.fill_nan"),
            "Polars keeps the Boolean literal through fill_nan. The measurement on a Boolean \
             column enters the unsupported is_not_nan kernel (#252)",
        )
        .saying("tables of Polars at Execution: `is_not_nan` operation not supported for dtype `bool`"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().one_of(
                "predicate",
                [
                    "a null of Null, Expr.is_in",
                    "a literal of Null, Expr.is_in",
                ],
            ),
            "Polars never ends on a null literal without an explicit dtype looked up in a value, \
             so no cell can ask it",
        )
        .saying("Polars never ends"),
    ];
    let binary: Vec<&str> = [
        "a literal of Binary, Expr.add",
        "a literal of Binary, Expr.eq",
        "a literal of Binary, Expr.fill_null",
        "a literal of Binary, Expr.ge",
        "a literal of Binary, Expr.is_between",
        "a literal of Binary, Expr.list.concat",
        "a null of Binary, Expr.add",
        "a null of Binary, Expr.eq",
        "a null of Binary, Expr.fill_null",
        "a null of Binary, Expr.ge",
        "a null of Binary, Expr.is_between",
        "a null of Binary, Expr.list.concat",
    ]
    .into();
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of("predicate", binary),
            "Polars refuses a numeric literal without an explicit dtype beside a `Binary` literal \
             or a null of `Binary` in these calls; the walk cannot tell the dtype of that argument \
             and lets the predicate through (#227)",
        )
        .saying_one_of(&[
            "could not evaluate comparison between",
            "could not evaluate '>=' comparison between",
            "failed to determine supertype of binary and",
            "'[binary, dyn ",
        ]),
    );
    known.extend(known_measured_in_a_select());
    known.extend(known_strings_measured_as_1d());
    known.extend(known_a_literal_without_dtype_beside_booleans_strings_and_nulls());
    known.extend(known_null_predicates());
    known.extend(known_predicates_of_categories());
    known.extend(known_group_arguments("predicate"));
    known.extend(known_numeric_arguments("predicate"));
    known.extend(known_nested_values("predicate"));
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of(
                "predicate",
                [
                    "the values, Expr.list.count_matches",
                    "the values, Expr.arr.count_matches",
                ],
            ),
            "a count of matches over the values of a group is a list of counts, which Polars \
             cannot cast to a Boolean; the walk lets it through for the lists of Booleans, dates, \
             times, datetimes, durations, nulls and decimals",
        )
        .saying("cannot cast List type")
        .shared(),
    );
    known
}

/// The keys that meet a category, fill an `Enum`, give `cat.to` a `String` or decode a string.
fn known_keys_of_categories_and_of_strings() -> Vec<Known<Kind>> {
    vec![
        a_string_is_no_code(methods("form", &["Expr.cat.to"]).is("class", "String")),
        a_number_beside_a_category(
            methods("form", &["Expr.list.concat"])
                .one_of("class", ["List(Categorical)", "List(Enum)"]),
        ),
        Known::new(
            Kind::WalkRefusesOnly,
            methods("form", &["Expr.fill_null"]).is("class", "Enum"),
            "Polars takes the `String` literal that fills this `Enum`, where the rule refuses it, \
             as Polars plans another dtype than it gives for some such fills: stricter by design \
             (a Polars bug candidate, #292)",
        )
        .saying("rule enum-fill-takes-no-string-literal"),
        Known::new(
            Kind::PolarsRefusesOnly,
            methods("form", &["Expr.bin.decode", "Expr.str.decode"])
                .one_of("class", ["Binary", "String"]),
            "the strings of the column are no hexadecimal, which Polars refuses at execution where \
             `strict` is true, its default: decided by the data",
        )
        .saying("invalid `hex` encoding"),
    ]
}

/// The predicates that meet a category, or give `cat.to` or a call a value that it does not hold.
fn known_predicates_of_categories() -> Vec<Known<Kind>> {
    let of_a_category = || {
        Pattern::new().contains_one_of(
            "predicate",
            ["a literal of Categorical, ", "a null of Categorical, "],
        )
    };
    vec![
        no_value_to_cast(Pattern::new().starts("predicate", "a null of ")),
        a_string_is_no_code(Pattern::new().is("predicate", "a null of String, Expr.cat.to")),
        a_number_beside_a_category(of_a_category()),
        a_number_beside_a_category(
            Pattern::new()
                .one_of("class", ["List(Categorical)", "List(Enum)"])
                .one_of(
                    "predicate",
                    [
                        "the first, Expr.list.concat",
                        "the values, Expr.list.concat",
                    ],
                ),
        ),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("class", ["Categorical", "Enum"])
                .one_of(
                    "predicate",
                    [
                        "a literal of Categorical, Expr.cast",
                        "a literal of String, Expr.cast",
                        "a null of Categorical, Expr.cast",
                    ],
                ),
            "the cast to the dtype of the column gives a category, which Polars cannot cast to \
             the `Boolean` that `having` needs; the walk lets it through (#257)",
        )
        .saying("cannot cast categorical types to Boolean"),
    ]
}

fn known_null_predicates() -> Vec<Known<Kind>> {
    let null_cast = || methods("predicate", &["Expr.cast"]).starts("predicate", "a null of ");
    vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().starts("predicate", "a null of Binary, "),
            "Polars gives what these calls make of a null of `Binary` without reading a value; the \
             tables measure the cast of non-null `Binary` values that the calls make, which Polars \
             refuses, and the walk keeps that refusal (#228)",
        )
        .saying("casting from BinaryView to"),
        Known::new(
            Kind::WalkRefusesOnly,
            null_cast().one_of("class", ["List(Int64)", "List(String)"]),
            "Polars casts a null with an explicit dtype to a null with another one in these cells; \
             the tables reflect the refusal to cast non-null values from the source dtype to a \
             list (#228)",
        )
        .saying_one_of(&[
            "to list type is not supported",
            "to List(Int64) not supported",
            "to List(String) not supported",
        ]),
        Known::new(
            Kind::WalkRefusesOnly,
            null_cast().is("class", "Null"),
            "Polars casts a null with an explicit dtype to Null; the tables reflect the refusal to \
             cast non-null values to Null (#228)",
        )
        .saying_one_of(&["to `null` failed", "to Null not supported"]),
        Known::new(
            Kind::WalkRefusesOnly,
            null_cast().one_of(
                "class",
                [
                    "Binary",
                    "Boolean",
                    "Date",
                    "Datetime(us)",
                    "Datetime(us, UTC)",
                    "Duration(us)",
                    "Time",
                ],
            ),
            "Polars gives a null its explicit dtype without casting any value; the tables measure \
             the corresponding unsupported cast on non-null values (#228)",
        )
        .saying_one_of(&[
            "to Binary not supported",
            "to Boolean not supported",
            "to Date not supported",
            "to Datetime('μs') not supported",
            "to Datetime('μs', 'UTC') not supported",
            "to Duration('μs') not supported",
            "to Time not supported",
            "casting from string to date is not supported",
            "casting from string to datetime is not supported",
            "casting from string to time is not supported",
        ]),
        Known::new(
            Kind::WalkRefusesOnly,
            methods(
                "predicate",
                &[
                    "Expr.cast",
                    "Expr.eq",
                    "Expr.eq_missing",
                    "Expr.ge",
                    "Expr.gt",
                    "Expr.le",
                    "Expr.lt",
                    "Expr.ne",
                    "Expr.ne_missing",
                ],
            )
            .starts("predicate", "a null of Duration(us), ")
            .one_of("class", ["Binary", "String"]),
            "Polars can cast a null duration to a string explicitly or for a comparison to a \
             string; the table measures a non-null duration, for which the cast is refused \
             (#228)",
        )
        .saying("casting from Duration('μs') to String not supported"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of(
                "predicate",
                [
                    "a null of String, Expr.dt.epoch",
                    "a null of String, Expr.dt.timestamp",
                ],
            ),
            "these time accessors on a null with an explicit dtype produce a null in Polars; the \
             table measures the attempted cast to `Datetime` on non-null strings (#228)",
        )
        .saying("casting from string to datetime is not supported"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("class", ["Binary", "String"])
                .is("predicate", "a null of Duration(us), Expr.is_between"),
            "Polars yields a null with a null duration and string bounds; the table measures a \
             comparison of a non-null duration to a string and keeps that refusal (#228)",
        )
        .saying("could not evaluate '>=' comparison"),
    ]
}

#[test]
fn a_having_predicate_of_every_class_is_what_polars_says() {
    predicates_verdicts().assert_agree(&predicates_known(), 3_000);
}

// ---------------------------------------------------------------------------
// No key, no aggregate, and group bys whose calls are not well formed

#[derive(Default)]
struct Bare {
    keys: Vec<Value>,
    finish: Value,
}

#[test]
fn a_group_by_with_no_key_or_no_aggregate_is_what_polars_says() {
    let mut finishes = Choices::new("finish")
        .with("an empty agg", call("LazyGroupBy.agg", json!({})))
        .with(
            "head(1)",
            call("LazyGroupBy.head", json!({ "n": integer(1) })),
        )
        .with(
            "an agg of a count",
            call(
                "LazyGroupBy.agg",
                json!({ "aggs": many(vec![column_then("n", vec![call("Expr.len", json!({}))])]) }),
            ),
        );
    for (label, entry) in axes::entries("finish", Applies::Grouped).iter() {
        if matches!(label, "LazyGroupBy.agg" | "LazyGroupBy.having") {
            continue;
        }
        if let Ok(called) = axes::call_of(entry, None) {
            finishes = finishes.with(label, called);
        }
    }
    let question = question();
    Grid::<Bare>::new("group-bare")
        .axis(
            Choices::of(
                "keys",
                [
                    ("no key", Vec::new()),
                    ("a key", vec![column("k")]),
                    ("two keys", vec![column("k"), column("n")]),
                ],
            ),
            |point, keys| point.keys.clone_from(keys),
        )
        .axis(finishes, |point, finish| point.finish = finish.clone())
        .judge(|point| {
            let keys = if point.keys.is_empty() {
                json!({})
            } else {
                by(point.keys.clone())
            };
            question.judge(Case::of_grouping(
                keys,
                vec![point.finish.clone()],
                World::get().of(&[]),
                Connections::new(),
            ))
        })
        .assert_agree(&[], 30);
}

#[test]
fn a_group_by_whose_calls_do_not_end_in_one_finishing_call_is_refused_before_polars_is_asked() {
    let having = || {
        call(
            "LazyGroupBy.having",
            json!({ "predicates": many(vec![Written::Boolean(true).expression(None)]) }),
        )
    };
    let call_sequences = Choices::of(
        "calls",
        [
            ("len", vec![len()]),
            ("having, len", vec![having(), len()]),
            ("no call", Vec::new()),
            ("having alone", vec![having()]),
            ("len, len", vec![len(), len()]),
            ("len, sum", vec![len(), call("LazyGroupBy.sum", json!({}))]),
            ("len, having", vec![len(), having()]),
            ("having, having, len", vec![having(), having(), len()]),
            (
                "agg, tail",
                vec![
                    call("LazyGroupBy.agg", json!({})),
                    call("LazyGroupBy.tail", json!({})),
                ],
            ),
            ("an expression method", vec![call("Expr.sum", json!({}))]),
        ],
    );
    let question = Question::any_refusal();
    let verdicts = Grid::<Option<Vec<Value>>>::new("group-call-sequences")
        .axis(call_sequences, |point, calls| *point = Some(calls.clone()))
        .judge(|point| {
            question.judge(Case::of_grouping(
                by(vec![column("n")]),
                point.clone().unwrap_or_default(),
                World::get().frame().clone(),
                Connections::new(),
            ))
        });
    // A cell that the document refuses is no cell Polars can be asked, and it says why.
    let known = vec![
        Known::new(
            Kind::Unbuildable,
            Pattern::new().one_of(
                "calls",
                [
                    "no call",
                    "having alone",
                    "len, len",
                    "len, sum",
                    "len, having",
                    "having, having, len",
                    "agg, tail",
                ],
            ),
            "the document refuses a group by whose calls do not end in exactly one finishing \
             call, with the reason, before Polars is asked",
        )
        .saying("not a document"),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().is("calls", "an expression method"),
            "a method of an expression is no call of a group by, which the document refuses where \
             it stands",
        )
        .saying("cannot be"),
    ];
    verdicts.assert_agree(&known, 2);
}

// ---------------------------------------------------------------------------
// What the engine reports a group gives

#[test]
fn a_column_that_is_not_aggregated_is_a_list_of_its_dtype_for_each_group_and_an_aggregate_is_not() {
    use dageist_editor::document::{Document, Outcome as Reported};
    use dageist_engine_contract::Dtype;
    use dageist_engine_contract::{Inputs, Location, Resolution, Segment, StepId, TimeZonePolicy};
    let world = World::get();
    let mut checked = 0;
    for (label, held) in world.columns("column").iter() {
        let dtype = from_polars_dtype(&held.dtype);
        let first = column_then(&held.name, vec![call("Expr.first", json!({}))]);
        let text = dageist_polars_fuzz::doc::document(vec![dageist_polars_fuzz::doc::grouping(
            "g",
            by(vec![column("n")]),
            vec![call(
                "LazyGroupBy.agg",
                json!({ "named_aggs": named(vec![("all", column(&held.name)), ("one", first)]) }),
            )],
        )]);
        let document = Document::read(&text, TimeZonePolicy::Validate).expect("a document");
        let report = with_engine(|context| {
            document.run_on(
                &Inputs::new(),
                &fixture_engine().working_rows_from_native(world.frame().clone()),
                context,
            )
        })
        .expect("the table has a schema");
        let step = &report.steps()[0];
        let Reported::Valid { schema, .. } = step.outcome() else {
            panic!("{label}: {:?}", step.outcome())
        };
        // Polars' own words for the dtypes, written by hand: a list of what the column has for the
        // values of each group, and what the column has for its first.
        let listed = Dtype::List(Box::new(dtype.clone()));
        assert_eq!(schema.get("all"), Some(&listed), "{label}");
        assert_eq!(schema.get("one"), Some(&dtype), "{label}");
        // The report says the same of the column alone and of its first, where they stand.
        let trace = |at: usize, methods: usize| {
            let location = Location::of_step(0, Some(StepId::new("g").expect("an id")))
                .then(Segment::Method(0))
                .then(Segment::Parameter("named_aggs".to_owned()))
                .then(Segment::Value(at));
            let expression = step
                .expressions()
                .iter()
                .find(|expression| expression.location() == &location)
                .unwrap_or_else(|| panic!("{label}: no expression at {location}"));
            match if methods == 0 {
                expression.root()
            } else {
                &expression.methods()[methods - 1]
            } {
                Resolution::Dtype(dtype) => dtype.clone(),
                other => panic!("{label}: {other:?}"),
            }
        };
        assert_eq!(trace(0, 0), listed, "{label}");
        assert_eq!(trace(1, 0), listed, "{label}");
        assert_eq!(trace(1, 1), dtype, "{label}");
        checked += 1;
    }
    assert!(checked > 40, "{checked} columns were checked");
}
