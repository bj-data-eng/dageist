//! Whether a method gives a scalar or one value per row where its receiver is a scalar and an
//! operand has one value per row, against what Polars gives, for every method of the catalogue that
//! takes an expression.
//!
//! Polars broadcasts a scalar receiver to each value of such an operand, so the call gives one
//! value per row. The catalogue holds that for each parameter, apart from how a numeric literal
//! without an explicit dtype adapts, and the walk reads it: a method added without saying so is
//! found here.

use dageist_polars::polars_types::polars_example_dtype;

use super::local::offer;

use polars::prelude::{DataFrame, DataType, IntoLazy, NamedFrom, Series};

use dageist_catalog::allowed::Representative;
use dageist_catalog::allowed::table::ResultLength;
use dageist_catalog::allowed::{Context, Outer};
use dageist_catalog::{Applies, Entry, Kind, Shape as ParameterShape};
use dageist_editor::allowed::{After, Chosen, InsertionPoint};
use dageist_polars::catalog::Argument;

use super::build::{
    column, entry, expression, expressions, integer, method, null_of, one_of, patterns,
    required_values, step,
};
use super::probe::measure;
use super::sample::Frames;

/// Whether the method gives a count of values that the data or its arguments decide. The walk
/// states that count from the arguments. These measurements of a scalar and of one value per row
/// cannot state it. `is_in` is given a list, which a column of the dtype these measurements give is
/// not, so the lists that it reads row by row are measured below.
fn gives_a_count(entry: &Entry) -> bool {
    dageist_catalog::Counting::of(entry, &[]).is_some() || entry.id().as_str() == "Expr.is_in"
}

/// A value of `dtype` that is a scalar: the integer 1 where it can be, and a null where not.
fn literal_of(dtype: &DataType) -> polars::prelude::Expr {
    one_of(dtype)
        .or_else(|_| null_of(dtype))
        .expect("a literal of the dtype")
}

/// The expression parameters of the method, with `name` the column `b` and every other that must
/// be given a literal of `operand`.
fn arguments(
    entry: &Entry,
    name: &str,
    operand: Representative,
    column_named: &str,
) -> Vec<(&'static str, Argument)> {
    let mut given: Vec<(&'static str, Argument)> = patterns(entry);
    given.extend(required_values(entry));
    for parameter in entry.parameters() {
        // A body is given with the required values.
        if parameter.body().is_some() || !matches!(parameter.kind(), Kind::Expression(_)) {
            continue;
        }
        let value = if parameter.name() == name {
            if column_named.is_empty() {
                literal_of(&polars_example_dtype(operand))
            } else {
                column(column_named)
            }
        } else if parameter.is_needed() {
            literal_of(&polars_example_dtype(operand))
        } else {
            continue;
        };
        given.push((
            parameter.name(),
            match parameter.shape() {
                ParameterShape::Many => expressions(vec![value]),
                _ => expression(value),
            },
        ));
    }
    given
}

/// What Polars gives for the method with the receiver `receiver_expr` and the parameter `name` the
/// expression `operand_column` stands for: a scalar or one value per row.
fn gives(
    entry: &'static Entry,
    name: &str,
    receivers: (Representative, bool),
    operand: Representative,
) -> Option<ResultLength> {
    let (receiver, is_scalar) = receivers;
    let aggregated = AGGREGATE_RECEIVER.contains(&(entry.id().as_str(), name));
    let frames = Frames::new(receiver, operand, &DataType::Int64);
    let plan = |frames: &Frames, empty: bool| {
        // A scalar receiver is a literal and its operand a column. A receiver of one value per row
        // is a column and its operand a literal.
        let call = method(
            entry,
            if is_scalar && aggregated {
                column("a").first()
            } else if is_scalar {
                literal_of(&polars_example_dtype(receiver))
            } else {
                column("a")
            },
            arguments(
                entry,
                name,
                operand,
                match (is_scalar, aggregated) {
                    // A string column with no null: Polars refuses a replacement of every match
                    // given a null in a chunk of one row, at more threads than the
                    // tables were measured at, so the one that holds a null measures nothing.
                    (true, true) if entry.id().as_str().starts_with("Expr.str.") => "g",
                    (true, true) => "b",
                    (true, false) => "b",
                    (false, _) => "",
                },
            ),
        )?;
        step(
            "LazyFrame.select",
            frames.left(empty),
            vec![("exprs", expressions(vec![call]))],
        )
    };
    measure(&plan, &frames)
        .ok()
        .and_then(|measured| measured.produces())
        .map(|produces| produces.result_length)
}

/// The first receiver and operand dtypes with which Polars allows the method with the parameter
/// `name` a column beside a literal receiver, and what it gives.
fn found(
    entry: &'static Entry,
    name: &str,
) -> Option<(Representative, Representative, ResultLength)> {
    // A parameter that takes no operand of one value per row is measured on the dtypes that are no
    // list or array: Python Polars 2.2.0 takes a list literal beside a column of what a replacement
    // lists, which it refuses for every other dtype.
    let listed = NOT_MEASURED
        .iter()
        .any(|(owner, parameter, _)| *owner == entry.id().as_str() && *parameter == name);
    let measured = || {
        Representative::MEASURED
            .into_iter()
            .filter(move |class| !(listed && class.is_nested()))
    };
    measured().find_map(|receiver| {
        measured().find_map(|operand| {
            gives(entry, name, (receiver, true), operand).map(|shape| (receiver, operand, shape))
        })
    })
}

/// The parameters measured with an aggregate of the column `a` as the scalar receiver, and not a
/// literal: Polars broadcasts a scalar string that is an aggregate to each value of what replaces
/// it. It refuses a string literal beside them for a table with no rows, which the tables count as
/// refused, so a literal receiver measures nothing of them. A scalar of a `List` or `Array` dtype
/// is the first of a column of them, for the tables make no literal of one.
const AGGREGATE_RECEIVER: [(&str, &str); 22] = [
    ("Expr.list.sample", "n"),
    ("Expr.list.sample", "fraction"),
    ("Expr.str.replace", "value"),
    ("Expr.str.replace_all", "value"),
    ("Expr.list.contains", "item"),
    ("Expr.list.gather_every", "n"),
    ("Expr.list.gather_every", "offset"),
    ("Expr.list.get", "index"),
    ("Expr.list.head", "n"),
    ("Expr.list.join", "separator"),
    ("Expr.list.shift", "n"),
    ("Expr.list.slice", "length"),
    ("Expr.list.slice", "offset"),
    ("Expr.list.tail", "n"),
    ("Expr.arr.contains", "item"),
    ("Expr.arr.get", "index"),
    ("Expr.arr.head", "n"),
    ("Expr.arr.join", "separator"),
    ("Expr.arr.shift", "n"),
    ("Expr.arr.slice", "length"),
    ("Expr.arr.slice", "offset"),
    ("Expr.arr.tail", "n"),
];

/// The parameters that Polars allows no operand of one value per row for, with why: nothing is
/// measured of them. The keys of `over` belong to the window, which has a rule of its own.
const NOT_MEASURED: [(&str, &str, &str); 34] = [
    ("Expr.over", "more_exprs", "a key of the window"),
    (
        "Expr.str.contains_any",
        "patterns",
        "Polars takes one list of strings for the whole column, not one for each value",
    ),
    (
        "Expr.str.replace_many",
        "patterns",
        "Polars takes one list of strings for the whole column, not one for each value",
    ),
    (
        "Expr.str.replace_many",
        "replace_with",
        "Polars takes one list of strings for the whole column, not one for each value",
    ),
    (
        "Expr.dt.add_business_days",
        "holidays",
        "Polars takes one list of dates, not one for each value",
    ),
    (
        "Expr.dt.is_business_day",
        "holidays",
        "Polars takes one list of dates, not one for each value",
    ),
    ("Expr.replace", "new", "the values a replacement lists"),
    (
        "Expr.replace_strict",
        "new",
        "the values a replacement lists",
    ),
    (
        "Expr.replace_strict",
        "default",
        "the values a replacement lists",
    ),
    (
        "Expr.list.count_matches",
        "element",
        "Polars takes a scalar only",
    ),
    (
        "Expr.arr.count_matches",
        "element",
        "Polars takes a scalar only",
    ),
    (
        "Expr.arr.join",
        "separator",
        "Polars takes a scalar only, and no `Array(String)` is among the classes measured",
    ),
    ("Expr.diff", "n", "Polars takes a scalar only"),
    ("Expr.get", "index", "Polars takes a scalar only"),
    ("Expr.index_of", "element", "Polars takes a scalar only"),
    ("Expr.pct_change", "n", "Polars takes a scalar only"),
    (
        "Expr.str.split_exact",
        "by",
        "Polars refuses a scalar string beside a column of separators where the table has no rows",
    ),
    (
        "Expr.str.splitn",
        "by",
        "Polars refuses a scalar string beside a column of separators where the table has no rows",
    ),
    ("Expr.shift", "n", "Polars takes a scalar only"),
    ("Expr.shift", "fill_value", "Polars takes a scalar only"),
    ("Expr.quantile", "quantile", "Polars takes a scalar only"),
    (
        "Expr.ewm_mean_by",
        "by",
        "Polars takes a key of as many values as the values it follows",
    ),
    (
        "Expr.ewm_sum_by",
        "by",
        "Polars takes a key of as many values as the values it follows",
    ),
    (
        "Expr.interpolate_by",
        "by",
        "Polars takes a key of as many values as the values it follows",
    ),
    (
        "Expr.rolling_max_by",
        "by",
        "Polars takes a key of as many values as the values it follows",
    ),
    (
        "Expr.rolling_mean_by",
        "by",
        "Polars takes a key of as many values as the values it follows",
    ),
    (
        "Expr.rolling_median_by",
        "by",
        "Polars takes a key of as many values as the values it follows",
    ),
    (
        "Expr.rolling_min_by",
        "by",
        "Polars takes a key of as many values as the values it follows",
    ),
    (
        "Expr.rolling_quantile_by",
        "by",
        "Polars takes a key of as many values as the values it follows",
    ),
    (
        "Expr.rolling_rank_by",
        "by",
        "Polars takes a key of as many values as the values it follows",
    ),
    (
        "Expr.rolling_std_by",
        "by",
        "Polars takes a key of as many values as the values it follows",
    ),
    (
        "Expr.rolling_sum_by",
        "by",
        "Polars takes a key of as many values as the values it follows",
    ),
    (
        "Expr.rolling_var_by",
        "by",
        "Polars takes a key of as many values as the values it follows",
    ),
    (
        "Expr.approx_quantile",
        "quantile",
        "Polars takes a scalar only",
    ),
];

#[test]
fn the_catalogue_says_for_each_expression_parameter_whether_polars_broadcasts_a_scalar_receiver() {
    let mut measured = 0;
    // The threads Polars runs on, which its pool says: a machine of one core has one as well.
    let one_thread = polars_core::runtime::THREAD_POOL.current_num_threads() == 1;
    for entry in dageist_catalog::entries()
        .iter()
        .filter(|entry| entry.applies() == Applies::Expression)
        // A method that gives a count of values that the data or the arguments decide gives that
        // count. The walk states it from the arguments. These measurements of a scalar and of one
        // value per row cannot state it.
        .filter(|entry| !gives_a_count(entry))
    {
        for parameter in entry.parameters().iter().filter(|parameter| {
            parameter.body().is_none() && matches!(parameter.kind(), Kind::Expression(_))
        }) {
            let id = entry.id().as_str();
            let name = parameter.name();
            match found(entry, name) {
                Some((receiver, operand, shape)) => {
                    let message = format!(
                        "{id} {name}: a literal {receiver} given a column {operand} gives {shape:?}"
                    );
                    if one_thread {
                        // On one thread, in some calls, Polars does not broadcast a literal to
                        // each value of a column, where it does on more threads. It never gives
                        // one value per row where the catalogue says it gives a scalar.
                        assert!(
                            shape != ResultLength::FrameLength || parameter.broadcasts(),
                            "{message}"
                        );
                    } else {
                        assert_eq!(
                            parameter.broadcasts(),
                            shape == ResultLength::FrameLength,
                            "{message}"
                        );
                    }
                    measured += 1;
                }
                None => {
                    assert!(
                        NOT_MEASURED
                            .iter()
                            .any(|(owner, parameter, _)| *owner == id && *parameter == name),
                        "Polars allows {id} {name} given a column beside a literal of no dtype: \
                         the test cannot say whether it broadcasts"
                    );
                    // A parameter that takes a scalar, or lists its values, does not broadcast.
                    if id != "Expr.over" {
                        assert!(!parameter.broadcasts(), "{id} {name}");
                    }
                }
            }
        }
    }
    assert!(measured > 30, "only {measured} parameters were measured");
}

#[test]
fn a_method_given_a_literal_beside_a_column_receiver_gives_what_the_tables_say() {
    // The other way round, a receiver of one value per row and a scalar operand: what the method
    // gives is what the table of its dtypes says, so the broadcast of a scalar receiver is the only
    // thing the walk adds.
    for entry in dageist_catalog::entries()
        .iter()
        .filter(|entry| entry.applies() == Applies::Expression)
        .filter(|entry| !gives_a_count(entry))
    {
        for parameter in entry.parameters().iter().filter(|parameter| {
            parameter.body().is_none() && matches!(parameter.kind(), Kind::Expression(_))
        }) {
            let Some((receiver, operand, _)) = found(entry, parameter.name()) else {
                continue;
            };
            let Some(polars) = gives(entry, parameter.name(), (receiver, false), operand) else {
                continue;
            };
            let insertion_point = InsertionPoint::new(
                Context::step(Outer::Select),
                After::Value {
                    dtype: receiver,
                    result_length: ResultLength::FrameLength,
                },
            );
            let verdict = offer(
                entry,
                &insertion_point,
                &Chosen::default().with_arguments(&[(parameter.name(), operand)]),
            );
            let Some(allowance) = verdict.allowance() else {
                continue;
            };
            assert_eq!(
                allowance.result_length(),
                polars,
                "{} {}: a column {receiver} given a literal {operand}",
                entry.id().as_str(),
                parameter.name()
            );
        }
    }
}

#[test]
fn the_parameters_of_a_method_that_gives_a_count_say_whether_polars_broadcasts_them() {
    // `gives_a_count` leaves these methods out of the measurements above, for what they give is
    // the count their arguments decide and not the scalar or one value per row that those compare.
    // What the catalogue says of each of their parameters is held to Polars here, by how many
    // values it gives of a literal receiver, a scalar, and a column of three rows for the
    // parameter.
    let _session = dageist_polars::PolarsSession::start();
    let lists = Series::new(
        "l".into(),
        [[1_i64, 2], [3, 4], [5, 6]].map(|pair| Series::new("".into(), pair)),
    );
    let frame = DataFrame::new(
        3,
        vec![
            Series::new("t".into(), [true, true, true]).into(),
            Series::new("i".into(), [0_i64, 0, 0]).into(),
            lists.into(),
        ],
    )
    .expect("columns of three rows");
    let rows = |id: &str, parameter: &str, given: &str| -> usize {
        let method_entry = entry(id);
        let shape = method_entry
            .parameters()
            .iter()
            .find(|candidate| candidate.name() == parameter)
            .expect("the entry has the parameter")
            .shape();
        let value = column(given);
        let argument = match shape {
            ParameterShape::Many => expressions(vec![value]),
            _ => expression(value),
        };
        let call = method(
            method_entry,
            integer(5),
            vec![(parameter_name(id, parameter), argument)],
        )
        .expect("the call builds");
        step(
            "LazyFrame.select",
            frame.clone().lazy(),
            vec![("exprs", expressions(vec![call]))],
        )
        .expect("a select")
        .collect()
        .expect("Polars runs it")
        .height()
    };
    // A scalar receiver with the three values of the parameter gives three values: the parameter
    // broadcasts.
    for (id, parameter, given) in [
        ("Expr.filter", "predicates", "t"),
        ("Expr.gather", "indices", "i"),
        ("Expr.search_sorted", "element", "i"),
        // A list column is read row by row.
        ("Expr.is_in", "other", "l"),
    ] {
        assert_eq!(rows(id, parameter, given), 3, "{id} {parameter}");
        assert!(
            entry(id)
                .parameters()
                .iter()
                .find(|candidate| candidate.name() == parameter)
                .is_some_and(dageist_catalog::Parameter::broadcasts),
            "{id} {parameter} broadcasts"
        );
    }
    // The counts and the indices that a method takes are scalars. Polars does not broadcast a
    // scalar receiver to them.
    for method_entry in dageist_catalog::entries()
        .iter()
        .filter(|candidate| dageist_catalog::Counting::of(candidate, &[]).is_some())
    {
        for parameter in method_entry
            .parameters()
            .iter()
            .filter(|parameter| parameter.role().is_a_count())
        {
            assert!(
                !parameter.broadcasts(),
                "{} {} takes a scalar",
                method_entry.id().as_str(),
                parameter.name()
            );
        }
    }
}

/// The name of the parameter `parameter` of the entry `id`, as the entry holds it.
fn parameter_name(id: &str, parameter: &str) -> &'static str {
    entry(id)
        .parameters()
        .iter()
        .find(|candidate| candidate.name() == parameter)
        .map(dageist_catalog::Parameter::name)
        .expect("the entry has the parameter")
}
