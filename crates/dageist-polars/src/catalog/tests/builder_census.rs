//! Exercises the typed dispatchers with an argument map that audits each name they read.

use std::collections::BTreeSet;
use std::fs::File;

use polars::lazy::frame::LazyGroupBy;
use polars::prelude::{
    DataFrame, DataType, Expr, IntoLazy, IntoSeries, LazyFrame, ListChunked, NamedFrom, Series,
    StructChunked, TimeUnit, col, lit, when,
};

use crate::catalog::{Argument, Arguments, Build, Conditional};
use crate::polars_types::polars_example_dtype;
use dageist_catalog::allowed::{Inner, Representative};
use dageist_catalog::{
    Decay, Dtypes, Entry, EntryId, Kind, Parameter, ParameterDefault, Role, Shape, ValueType,
};
use dageist_engine_contract::BuildError;

use super::build::{builder_for, expression_arg as expression, function, many};

const PATTERN: &str = "(?<g>a)";

/// The three-row builder specimens, with the same nulls and grouping/join keys as the census.
struct Frames {
    left: LazyFrame,
    other: LazyFrame,
    on_g: DataFrame,
}

impl Frames {
    fn new() -> Self {
        let side = |[a, b, f, k, g, h]: [&str; 6]| {
            DataFrame::new(
                3,
                vec![
                    ints(a).into(),
                    ints(b).into(),
                    Series::new(f.into(), [Some(true), Some(false), Some(true)]).into(),
                    Series::new(k.into(), [1_i64, 1, 2]).into(),
                    Series::new(g.into(), ["x", "y", "x"]).into(),
                    Series::new(h.into(), ["x", "x", "y"]).into(),
                    Series::full_null("key".into(), 3, &DataType::Int64).into(),
                    Series::new("u".into(), [1_i64, 2, 3]).into(),
                ],
            )
            .expect("columns of three rows")
            .lazy()
        };
        Self {
            left: side(["a", "b", "f", "k", "g", "h"]),
            other: side(["ra", "rb", "rf", "rk", "rg", "rh"]),
            on_g: DataFrame::new(2, vec![Series::new("g".into(), ["x", "y"]).into()])
                .expect("a column of two rows"),
        }
    }
}

fn ints(name: &str) -> Series {
    Series::new(name.into(), [Some(1_i64), None, Some(3)])
}

fn integer_list(name: &str, rows: [Option<&[i64]>; 3]) -> Series {
    ListChunked::from_iter(
        rows.into_iter()
            .map(|row| row.map(|row| Series::new("".into(), row))),
    )
    .into_series()
    .with_name(name.into())
}

fn series(dtype: Representative, name: &str) -> Series {
    match dtype {
        Representative::String => Series::new(name.into(), [Some("1d"), None, Some("2d")]),
        // No integer is cast to a `Categorical`, which the `cat` methods follow.
        Representative::Categorical => Series::new(name.into(), [Some("1d"), None, Some("2d")])
            .cast(&polars_example_dtype(dtype))
            .expect("strings cast to a `Categorical`"),
        Representative::Boolean => Series::new(name.into(), [Some(true), None, Some(false)]),
        Representative::List(Inner::Int64) => integer_list(name, [Some(&[1, 2]), None, Some(&[3])]),
        Representative::Array(Inner::Int64) => {
            integer_list(name, [Some(&[1, 2]), None, Some(&[3, 4])])
                .cast(&polars_example_dtype(dtype))
                .expect("lists of two cast to an array of two")
        }
        Representative::Struct => StructChunked::from_series(
            name.into(),
            3,
            [
                ints("x"),
                Series::new("y".into(), [Some("a"), None, Some("c")]),
            ]
            .iter(),
        )
        .expect("two columns of three rows make a struct")
        .into_series(),
        other => ints(name)
            .cast(&polars_example_dtype(other))
            .unwrap_or_else(|error| panic!("integers cast to {other}: {error}")),
    }
}

fn function_of(id: &str, given: impl IntoIterator<Item = (&'static str, Argument)>) -> Expr {
    let entry = dageist_catalog::entry(id).expect("a function entry");
    let args = Arguments::for_entry(entry, given).expect("valid function arguments");
    function(id, &args).expect("the function builds")
}

fn column(name: &str) -> Expr {
    function_of(
        "polars.col",
        [("name", Argument::Columns(vec![name.to_owned()]))],
    )
}

fn integer(value: i64) -> Expr {
    function_of("polars.lit", [("value", Argument::Integer(value))])
}

fn boolean(value: bool) -> Expr {
    function_of("polars.lit", [("value", Argument::Boolean(Some(value)))])
}

fn expressions(exprs: Vec<Expr>) -> Argument {
    many(exprs.into_iter().map(expression).collect())
}

type Given = Vec<(&'static str, Argument)>;

fn representative(dtypes: &[Dtypes]) -> Representative {
    match dtypes.first().copied().unwrap_or(Dtypes::Any) {
        Dtypes::Any | Dtypes::Numeric | Dtypes::Integer => Representative::Int64,
        Dtypes::Temporal | Dtypes::Datetime => Representative::Datetime,
        Dtypes::Date => Representative::Date,
        Dtypes::Time => Representative::Time,
        Dtypes::Duration => Representative::Duration,
        Dtypes::String => Representative::String,
        Dtypes::Binary => Representative::Binary,
        Dtypes::Categorical => Representative::Categorical,
        Dtypes::Boolean => Representative::Boolean,
        Dtypes::List => Representative::List(Inner::Int64),
        Dtypes::Array => Representative::Array(Inner::Int64),
        Dtypes::Struct => Representative::Struct,
    }
}

fn specimen(entry: &Entry, name: &str, kind: Kind, frames: &Frames) -> Argument {
    let id = entry.id().as_str();
    match kind {
        Kind::Expression(dtypes) => expression(match (id, name) {
            (_, "predicates") => boolean(true),
            (_, "partition_by" | "by" | "order_by" | "more_by")
                if !id.starts_with("Expr.str.") && !id.starts_with("Expr.dt.") =>
            {
                column("k")
            }
            (_, "year") => integer(2024),
            (_, "month" | "day") => integer(1),
            ("LazyFrame.pivot", "aggregate_function") => function_of("polars.element", []).sum(),
            ("polars.date_range" | "polars.date_ranges", "start" | "end") => {
                integer(1).cast(DataType::Date)
            }
            ("polars.datetime_range" | "polars.datetime_ranges", "start" | "end") => {
                integer(1).cast(DataType::Datetime(TimeUnit::Microseconds, None))
            }
            ("polars.time_range" | "polars.time_ranges", "start" | "end") => {
                integer(1).cast(DataType::Time)
            }
            ("Expr.dt.combine", "time") => integer(1).cast(DataType::Time),
            ("Expr.dt.offset_by" | "Expr.dt.round" | "Expr.dt.truncate", "by" | "every") => {
                lit("1d")
            }
            _ if id.starts_with("Expr.str.")
                && matches!(name, "by" | "characters" | "prefix" | "suffix" | "value") =>
            {
                lit("a")
            }
            _ => match representative(dtypes) {
                Representative::String => lit("a"),
                Representative::Boolean => boolean(true),
                Representative::Int64 => integer(1),
                dtype => integer(1).cast(polars_example_dtype(dtype)),
            },
        }),
        Kind::Column => Argument::Columns(vec![
            match (id, name) {
                ("LazyFrame.pivot", "on") => "g",
                ("LazyFrame.pivot", "index") => "k",
                (_, "constraints") => "k",
                _ => "a",
            }
            .to_owned(),
        ]),
        Kind::Field => Argument::Field("x".to_owned()),
        Kind::Value(ValueType::Integer | ValueType::Any | ValueType::AnyOrList) => {
            Argument::Integer(2)
        }
        Kind::Value(ValueType::Float) => Argument::Float(0.5),
        Kind::Value(ValueType::String) => Argument::String("z".to_owned()),
        Kind::Value(ValueType::Date) => panic!("{id}.{name} needs a built date specimen"),
        Kind::Boolean => Argument::Boolean(Some(false)),
        Kind::Choice(words) => Argument::Choice(words[0].to_owned()),
        // `strptime` parses a string as a `Date`, a `Datetime` or a `Time`, and refuses any other
        // dtype.
        Kind::Dtype if id == "Expr.str.strptime" => Argument::Dtype(DataType::Date),
        Kind::Dtype => Argument::Dtype(DataType::Int64),
        Kind::Duration => Argument::Duration(
            match id {
                "polars.datetime_range" => "1ns",
                "polars.time_range" | "polars.time_ranges" => "1h",
                _ => "1d",
            }
            .to_owned(),
        ),
        Kind::Pattern => Argument::Pattern(PATTERN.to_owned()),
        Kind::TimeZone => Argument::TimeZone(Some("UTC".to_owned())),
        Kind::Table if name == "on_columns" => Argument::Table(frames.on_g.clone().lazy()),
        Kind::Table => Argument::Table(frames.other.clone()),
        Kind::Path => Argument::Path("specimen.parquet".to_owned()),
        Kind::Held(_) => panic!("{id}.{name} takes no argument"),
        Kind::Pairs(key, value) => Argument::Pairs(vec![(
            specimen(entry, name, *key, frames),
            specimen(entry, name, *value, frames),
        )]),
        Kind::ColumnDtypes => Argument::Pairs(vec![(
            specimen(entry, name, Kind::Column, frames),
            specimen(entry, name, Kind::Dtype, frames),
        )]),
    }
}

fn shaped(parameter: &Parameter, value: Argument) -> Argument {
    match parameter.shape() {
        Shape::Many => Argument::Many(vec![value]),
        Shape::One | Shape::PerItem(_) => value,
    }
}

fn sample_for(entry: &Entry, parameter: &Parameter, frames: &Frames) -> Argument {
    let value = match (parameter.kind(), parameter.role()) {
        (Kind::Expression(_), Role::Base) => expression(lit(2.0_f64)),
        (Kind::Expression(_), Role::Share) => expression(lit(0.5_f64)),
        // A decay inside the range of the way it is given: the span is one or more.
        (Kind::Value(ValueType::Float), _) if parameter.decay() == Some(Decay::Span) => {
            Argument::Float(2.0)
        }
        // A template has a placeholder for each of the expressions it is given, which is one.
        (Kind::Value(ValueType::String), _)
            if entry.id().as_str() == "polars.format" && parameter.name() == "f_string" =>
        {
            Argument::String("{}".to_owned())
        }
        // The labels of bins are a list of strings or `False`.
        (Kind::Value(ValueType::AnyOrList), _) if parameter.name() == "labels" => {
            Argument::Boolean(Some(false))
        }
        (kind, _) => specimen(entry, parameter.name(), kind, frames),
    };
    shaped(parameter, value)
}

fn set(given: &mut Given, name: &'static str, value: Argument) {
    given.retain(|(key, _)| *key != name);
    given.push((name, value));
}

fn key(name: &str) -> Argument {
    expressions(vec![column(name)])
}

fn baseline(entry: &Entry, frames: &Frames) -> Given {
    let mut given = entry
        .parameters()
        .iter()
        .filter(|parameter| parameter.is_needed())
        .map(|parameter| (parameter.name(), sample_for(entry, parameter, frames)))
        .collect::<Given>();
    match entry.id().as_str() {
        "LazyFrame.group_by" => given.push(("by", key("k"))),
        "LazyFrame.join" => given.push(("on", key("u"))),
        // One key, which both tables hold, and not a list of keys.
        "LazyFrame.join_asof" => given.push(("on", expression(column("u")))),
        // A merge takes a table of the schema it starts from.
        "LazyFrame.merge_sorted" => {
            set(&mut given, "other", Argument::Table(frames.left.clone()));
        }
        "LazyFrame.pivot" => given.push(("index", Argument::Columns(vec!["k".to_owned()]))),
        "Expr.over" => given.push(("partition_by", key("k"))),
        // The one placeholder of the template is written of one expression.
        "polars.format" => given.push(("args", key("a"))),
        "polars.when" | "Then.when" | "ChainedThen.when" | "LazyFrame.join_where" => {
            given.push(("predicates", expressions(vec![boolean(true)])));
        }
        _ => {}
    }
    given
}

/// Supply the companions needed for an optional argument to reach its builder branch.
fn with_option(
    entry: &Entry,
    base: &[(&'static str, Argument)],
    name: &'static str,
    value: Argument,
) -> Given {
    let mut given = base.to_vec();
    match (entry.id().as_str(), name) {
        ("LazyFrame.join", "left_on" | "right_on") => {
            given.retain(|(key, _)| *key != "on");
            given.extend([("left_on", key("k")), ("right_on", key("rk"))]);
            return given;
        }
        ("LazyFrame.join_asof", "left_on" | "right_on") => {
            given.retain(|(key, _)| *key != "on");
            given.extend([
                ("left_on", expression(column("u"))),
                ("right_on", expression(column("u"))),
            ]);
            return given;
        }
        // Both tables hold `key`, and `by_left` and `by_right` name a column of each.
        ("LazyFrame.join_asof", "by") => {
            given.push((
                "by",
                Argument::Many(vec![Argument::Columns(vec!["key".to_owned()])]),
            ));
            return given;
        }
        ("LazyFrame.join_asof", "by_left" | "by_right") => {
            given.extend([
                (
                    "by_left",
                    Argument::Many(vec![Argument::Columns(vec!["k".to_owned()])]),
                ),
                (
                    "by_right",
                    Argument::Many(vec![Argument::Columns(vec!["rk".to_owned()])]),
                ),
            ]);
            return given;
        }
        // The key of both tables is `u`, which both hold.
        ("LazyFrame.update", "on") => {
            given.push((
                "on",
                Argument::Many(vec![Argument::Columns(vec!["u".to_owned()])]),
            ));
            return given;
        }
        ("LazyFrame.update", "left_on" | "right_on") => {
            given.retain(|(key, _)| *key != "on");
            given.extend([
                (
                    "left_on",
                    Argument::Many(vec![Argument::Columns(vec!["k".to_owned()])]),
                ),
                (
                    "right_on",
                    Argument::Many(vec![Argument::Columns(vec!["rk".to_owned()])]),
                ),
            ]);
            return given;
        }
        ("LazyFrame.join", "how") if matches!(&value, Argument::Choice(word) if word == "cross") => {
            given.retain(|(key, _)| *key != "on");
        }
        ("LazyFrame.pivot", "values") => given.retain(|(key, _)| *key != "index"),
        ("Expr.fill_null" | "LazyFrame.fill_null", "strategy" | "limit") => {
            given.retain(|(key, _)| *key != "value");
            if name == "limit" {
                given.push(("strategy", Argument::Choice("forward".to_owned())));
            }
        }
        // A dtype is given in place of the `signed` a step always gives, and Python refuses both.
        ("Expr.reinterpret", "dtype") => given.retain(|(key, _)| *key != "signed"),
        // The decay is given as one of four numeric values and no more, so the one tried takes the
        // place of the centre of mass the baseline gives.
        (_, "span" | "half_life" | "alpha")
            if entry.parameters().iter().any(|p| p.decay().is_some()) =>
        {
            given.retain(|(key, _)| *key != "com");
        }
        ("Expr.over", "order_by") => given.retain(|(key, _)| *key != "partition_by"),
        ("Expr.over", "descending" | "nulls_last") => given.push(("order_by", key("u"))),
        ("Expr.str.split", "strict") => given.push(("literal", Argument::Boolean(Some(false)))),
        // Polars cuts an array as an array only by a length it is told, not to the end.
        ("Expr.arr.slice", "as_array") => given.push(("length", expression(integer(1)))),
        ("polars.when" | "Then.when" | "ChainedThen.when", "constraints") => {
            given.retain(|(key, _)| *key != "predicates");
        }
        _ => {}
    }
    set(&mut given, name, value);
    given
}

fn group(frames: &Frames) -> LazyGroupBy {
    frames.left.clone().group_by([column("k")])
}

fn condition_before(id: &str) -> Conditional {
    let root = when(boolean(true));
    match id {
        "When.then" => Conditional::When(root),
        "Then.when" | "Then.otherwise" => Conditional::Then(root.then(integer(1))),
        "ChainedWhen.then" => Conditional::ChainedWhen(root.then(integer(1)).when(boolean(false))),
        "ChainedThen.when" | "ChainedThen.otherwise" => {
            Conditional::ChainedThen(root.then(integer(1)).when(boolean(false)).then(integer(2)))
        }
        _ => panic!("choose the predecessor of {id}"),
    }
}

fn invoke(
    entry: &Entry,
    build: Build,
    frames: &Frames,
    given: Given,
    invoked: &mut BTreeSet<EntryId>,
) -> Result<(), BuildError> {
    let arguments = Arguments::for_entry(entry, given)
        .unwrap_or_else(|error| panic!("invalid census specimen for {:?}: {error}", entry.id()))
        .audit_lookups(entry);
    let result = match build {
        Build::Reader(build) => build(an_opened_file(), &arguments).map(drop),
        // The builder takes the file into the plan and writes it only when the plan is
        // collected, which the census does not do.
        Build::Writer(build) => build(an_opened_file(), frames.left.clone(), &arguments).map(drop),
        Build::Expression(build) => {
            // `exclude` follows a selection of columns, which a literal is not.
            let receiver = if entry.id().as_str() == "Expr.exclude" {
                col("receiver")
            } else {
                lit(series(representative(entry.accepts()), "receiver"))
            };
            build(receiver, &arguments).map(drop)
        }
        Build::Frame(build) => build(frames.left.clone(), &arguments).map(drop),
        Build::Grouping(build) => build(frames.left.clone(), &arguments).map(drop),
        Build::GroupedMethod(build) => build(group(frames), &arguments).map(drop),
        Build::GroupedEnd(build) => build(group(frames), &arguments).map(drop),
        Build::Function(build) => build(&arguments).map(drop),
        Build::Condition(build) => build(&arguments).map(drop),
        Build::ConditionMethod(build) => {
            build(condition_before(entry.id().as_str()), &arguments).map(drop)
        }
        Build::ConditionEnd(build) => {
            build(condition_before(entry.id().as_str()), &arguments).map(drop)
        }
    };
    invoked.insert(entry.id());
    result
}

/// An opened file, which the builder of a reader or a writer entry takes and does not use.
fn an_opened_file() -> File {
    File::open(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")).expect("the crate's manifest")
}

fn expect_option(entry: &Entry, name: &str, value: &Argument, result: Result<(), BuildError>) {
    match (entry.id().as_str(), name, value) {
        // These Python modes are declared and deliberately refused by the step builder.
        (_, "eager" | "allow_object", Argument::Boolean(Some(true)))
        | ("polars.struct", "schema", _) => assert!(
            matches!(result, Err(BuildError::Rejected(_))),
            "{:?}.{name}: {result:?}",
            entry.id(),
        ),
        _ => result.unwrap_or_else(|error| panic!("{:?}.{name}: {error}", entry.id())),
    }
}

#[test]
fn every_builder_reads_only_its_declared_arguments() {
    let _session = crate::PolarsSession::start();
    let frames = Frames::new();
    let mut invoked = BTreeSet::new();
    for entry in dageist_catalog::entries() {
        let build = builder_for(entry);
        let base = baseline(entry, &frames);
        invoke(entry, build, &frames, base.clone(), &mut invoked)
            .unwrap_or_else(|error| panic!("{:?} baseline: {error}", entry.id()));

        for parameter in entry.parameters() {
            let name = parameter.name();
            if parameter.is_needed() {
                let mut omitted = base.clone();
                omitted.retain(|(key, _)| *key != name);
                let result = invoke(entry, build, &frames, omitted, &mut invoked);
                if parameter.default() == ParameterDefault::Required {
                    assert!(
                        matches!(&result, Err(BuildError::Missing { parameter }) if parameter.as_ref() == name),
                        "{:?} without required {name}: {result:?}",
                        entry.id(),
                    );
                }
                continue;
            }

            let mut values = match parameter.kind() {
                Kind::Held(_) => continue,
                Kind::Choice(words) => words
                    .iter()
                    .map(|word| Argument::Choice((*word).to_owned()))
                    .collect(),
                Kind::Boolean => {
                    let mut booleans = vec![
                        Argument::Boolean(Some(false)),
                        Argument::Boolean(Some(true)),
                    ];
                    if parameter.default() == ParameterDefault::Python("None") {
                        booleans.push(Argument::Boolean(None));
                    }
                    // A week mask is a Boolean for each day of the week.
                    if parameter.shape() == Shape::Many {
                        booleans = booleans
                            .into_iter()
                            .map(|boolean| Argument::Many(vec![boolean; 7]))
                            .collect();
                    }
                    booleans
                }
                Kind::TimeZone if parameter.takes_no_time_zone() => vec![
                    sample_for(entry, parameter, &frames),
                    Argument::TimeZone(None),
                ],
                _ => vec![sample_for(entry, parameter, &frames)],
            };
            if matches!(parameter.shape(), Shape::PerItem(_)) {
                values.extend(
                    values
                        .clone()
                        .into_iter()
                        .map(|value| Argument::Many(vec![value])),
                );
            }
            for value in values {
                let given = with_option(entry, &base, name, value.clone());
                let result = invoke(entry, build, &frames, given, &mut invoked);
                expect_option(entry, name, &value, result);
            }
        }
    }

    let expected: BTreeSet<_> = dageist_catalog::entries().iter().map(Entry::id).collect();
    assert_eq!(invoked, expected);
}
