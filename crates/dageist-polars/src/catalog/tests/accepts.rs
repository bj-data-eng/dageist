//! What each expression method says it accepts, asked of Polars: the method is
//! built on a column of every dtype it claims, and Polars resolves it against
//! the table's schema and runs it on the table's rows; then on a column of a
//! dtype it does not claim, and Polars refuses it.
//!
//! Polars is the authority here: an entry that claims a dtype Polars refuses,
//! or leaves out one it needs to offer, is wrong.
//!
//! A method that takes an operand, such as `add`, accepts a receiver when Polars resolves it
//! with some column of the table as the operand: a datetime has no sum with a datetime, and
//! one with a duration. It refuses a receiver only when it refuses every column.

use polars::prelude::{
    Categories, DataType, Expr, FrozenCategories, LazyFrame, NonExistent, PolarsError,
    PolarsResult, TimeZone, as_struct, col, concat_list, element, lit,
};

use crate::catalog::{Argument, Arguments, Build};
use dageist_catalog::{
    Applies, Body, Dtypes, Entry, Kind, Role, Shape, ValueType, Variadic, entries,
};

use super::build::{builder_for, expression_arg, many, sample};

/// The group of dtypes the catalogue names `key`, which a list or an array is one of.
fn group(key: &str) -> Dtypes {
    Dtypes::ALL
        .into_iter()
        .find(|group| group.key() == key)
        .unwrap_or_else(|| panic!("the catalogue has no group of dtypes called {key}"))
}

/// The sample table with a column of `Time`, one of a `Datetime` in a time zone, a column of lists
/// of two integers, one of arrays of two and one of structs of an integer `x` and a string `y`,
/// which it lacks.
fn sample_with_more_dtypes() -> LazyFrame {
    sample().with_columns([
        concat_list([col("i"), col("i") * lit(10)])
            .expect("a list of two")
            .alias("l"),
        concat_list([col("i"), col("i") * lit(10)])
            .expect("a list of two")
            .list()
            .to_array(2)
            .alias("ar"),
        concat_list([col("s"), col("s")])
            .expect("a list of two")
            .alias("ls"),
        concat_list([col("s"), col("s")])
            .expect("a list of two")
            .list()
            .to_array(2)
            .alias("as"),
        as_struct(vec![col("i").alias("x"), col("s").alias("y")]).alias("st"),
        col("s").cast(DataType::Binary).alias("bn"),
        col("s")
            .cast(DataType::from_categories(Categories::global()))
            .alias("ct"),
        col("s")
            .cast(DataType::from_frozen_categories(
                FrozenCategories::new(["a", "b", "c"]).expect("categories that differ"),
            ))
            .alias("en"),
        col("s")
            .str()
            .replace_all(lit("^.*$"), lit("null"), false)
            .alias("js"),
        col("ts").dt().time().alias("tm"),
        col("ts")
            .dt()
            .replace_time_zone(
                TimeZone::opt_try_new(Some("UTC")).expect("a zone"),
                lit("raise"),
                NonExistent::Raise,
            )
            .alias("tz"),
    ])
}

/// The dtype of the column `name` of the table.
fn dtype_of(name: &str) -> DataType {
    sample_with_more_dtypes()
        .collect_schema()
        .expect("the table has a schema")
        .get(name)
        .expect("the table has the column")
        .clone()
}

/// Each column of the table, and the groups of dtypes its dtype belongs to.
fn columns() -> Vec<(&'static str, Vec<Dtypes>)> {
    vec![
        ("i", vec![Dtypes::Numeric, Dtypes::Integer]),
        ("f", vec![Dtypes::Numeric]),
        ("ts", vec![Dtypes::Temporal, Dtypes::Datetime]),
        ("tz", vec![Dtypes::Temporal, Dtypes::Datetime]),
        ("d", vec![Dtypes::Temporal, Dtypes::Date]),
        ("tm", vec![Dtypes::Temporal, Dtypes::Time]),
        ("dur", vec![Dtypes::Temporal, Dtypes::Duration]),
        ("s", vec![Dtypes::String]),
        ("b", vec![Dtypes::Boolean]),
        ("l", vec![group("List")]),
        ("ar", vec![group("Array")]),
        ("st", vec![group("Struct")]),
        ("ct", vec![Dtypes::Categorical]),
        ("en", vec![Dtypes::Categorical]),
        // Last, so that it is not the first column an entry does not claim where there is
        // another: the refusal test asks of it besides that one.
        ("bn", vec![Dtypes::Binary]),
    ]
}

/// The methods that join the strings in a list or an array, which Polars refuses for any
/// other element: they are asked of the sample's lists and arrays of strings, `ls` and
/// `as`.
const JOIN_STRINGS_OF: [&str; 2] = ["Expr.arr.join", "Expr.list.join"];

/// The methods that Python Polars 2.2.0 takes a list and an array for, which the catalogue does not
/// offer: the greatest and the least list, and the approximate quantile of each index across the
/// rows. What a method of lists says is what the values of a list are asked, and what a struct says
/// is what its fields are asked.
const TAKEN_OF_NESTED_VALUES: [&str; 5] = [
    "Expr.approx_quantile",
    "Expr.max",
    "Expr.min",
    "Expr.nan_max",
    "Expr.nan_min",
];

/// The methods that give a column for each field of a struct, which the one column `out` the
/// sample is asked for cannot hold: `unnest` is `field("*")`, and what Polars takes of it is asked
/// of documents, in `tests/document/structs.rs`.
const GIVE_SEVERAL_COLUMNS: [&str; 1] = ["Expr.struct.unnest"];

/// The methods of the `struct` and the `list` namespaces that Polars takes a column of any dtype
/// for: `struct.json_encode` encodes an integer or string as JSON as it does a struct, and
/// `list.explode` is the native explode of the expression, which gives a column that is no list as
/// it is, whatever the Booleans, and an array as `arr.explode` does. The tables measure each after
/// every class they hold, and the walk and the editor's offers follow them, so the editor offers
/// each after a column of any such class and not after a column of no class (#237); what the
/// catalogue claims of each in `accepts`, a struct and a list, is the narrower claim.
const TAKEN_OF_ANY_DTYPE: [&str; 2] = ["Expr.struct.json_encode", "Expr.list.explode"];

/// The methods that Polars panics on for a dtype they do not accept, which it resolves the schema
/// of: the five that read the strings of categories. Their rule refuses each such call, and the
/// panic tests of the engine-fuzz package run each in a process of its own.
const PANICS_ON_OTHER_DTYPES: [&str; 5] = [
    "Expr.cat.ends_with",
    "Expr.cat.len_bytes",
    "Expr.cat.len_chars",
    "Expr.cat.slice",
    "Expr.cat.starts_with",
];

/// The columns that Polars takes a method for and the catalogue refuses by a rule: `cat.to` of
/// strings, which Polars takes as codes, so that a string that is no number becomes a null with no
/// error.
const REFUSED_THOUGH_TAKEN: [(&str, &str); 1] = [("Expr.cat.to", "s")];

/// The methods that read a time zone a `Datetime` has: Polars refuses the sample's `ts`, which has
/// none, and the sample's `tz` is the column of the group they take.
const TIME_ZONE_AWARE_ONLY: [&str; 2] = ["Expr.dt.base_utc_offset", "Expr.dt.dst_offset"];

/// Whether a column of the groups `groups` is one an entry accepting `accepts` takes.
fn accepted(accepts: &[Dtypes], groups: &[Dtypes]) -> bool {
    accepts.contains(&Dtypes::Any) || groups.iter().any(|group| accepts.contains(group))
}

/// Whether `entry` takes an operand beside what it follows, a column of the table that its
/// receiver has no say in.
fn takes_an_operand(entry: &Entry) -> bool {
    entry.parameters().iter().any(|parameter| {
        matches!(
            parameter.role(),
            Role::Operand
                | Role::Filler
                | Role::Exponent
                | Role::Divisor
                | Role::RoundedDivisor
                | Role::Base
                | Role::Bound
        ) && matches!(parameter.kind(), Kind::Expression(_))
    })
}

/// The arguments with which `entry` is used on `column`: its required parameters, each an
/// expression that suits it, and those an expression method cannot do without. An operand is
/// `operand`, a column of the table; the other expressions are `column` itself.
fn arguments_for(entry: &Entry, column: &str, operand: &str) -> Arguments {
    let mut given: Vec<(&str, Argument)> = entry
        .parameters()
        .iter()
        // `and_(*others)` and `clip` are their receiver as it was without an operand or a bound,
        // and so say nothing of the receiver's dtype: they are given one, as a step is.
        .filter(|parameter| parameter.is_needed())
        .map(|parameter| {
            let value = match parameter.kind() {
                // `arr.eval` without `as_list` takes a body of the height of a column, which a
                // column of the table, one value in a body, is not: the elements are one.
                Kind::Expression(_) if parameter.body() == Some(Body::ArrayElements) => {
                    expression_arg(element())
                }
                // `cumulative_eval` takes a body that is a scalar.
                Kind::Expression(_) if parameter.body() == Some(Body::PrefixElements) => {
                    expression_arg(element().last())
                }
                // `by` of `dt.offset_by` is a duration string; anything else is compared with,
                // or taken from, a column of the table.
                Kind::Expression(&[Dtypes::String]) => expression_arg(lit("1d")),
                // The `Time` `combine` puts on a `Date` or a `Datetime`.
                Kind::Expression(&[Dtypes::Time]) => expression_arg(col("tm")),
                // What the method keeps is chosen by a test that holds for some of the values.
                Kind::Expression(&[Dtypes::Boolean]) => expression_arg(col("b")),
                // The first index of what a method gathers or gets, which Polars takes of any list
                // and column; an index out of bounds of the lists is refused at execution.
                Kind::Expression(&[Dtypes::Integer])
                    if matches!(parameter.name(), "indices" | "index") =>
                {
                    expression_arg(lit(0))
                }
                // The first index of every list, as one list of the index, which Polars gathers
                // from lists of any length at least one.
                Kind::Expression(_)
                    if entry.id().as_str() == "Expr.list.gather"
                        && parameter.name() == "indices" =>
                {
                    expression_arg(concat_list([lit(0)]).expect("a list of one index"))
                }
                // The key a rolling window of a `Duration`, or an exponentially weighted method
                // that follows time, follows: a `Datetime` of the table, which rises, whatever the
                // values are.
                Kind::Expression(_)
                    if parameter.name() == "by"
                        && (entry.id().as_str().starts_with("Expr.rolling_")
                            || entry.id().as_str().starts_with("Expr.ewm_")) =>
                {
                    expression_arg(col("ts"))
                }
                // What `index_of` looks for is a scalar of the column it follows, which is a dtype
                // the column holds whatever it is.
                Kind::Expression(_) if entry.id().as_str() == "Expr.index_of" => {
                    expression_arg(col(column).first())
                }
                // What `extend_constant` repeats is a scalar cast to the dtype of what it follows,
                // which Polars casts a value of that dtype to whatever the dtype is.
                Kind::Expression(_)
                    if entry.id().as_str() == "Expr.extend_constant"
                        && parameter.name() == "value" =>
                {
                    expression_arg(col(column).first())
                }
                // The patterns of a `str` method that matches many at once, and what replaces
                // them, are one list for the whole column: Polars refuses a flat string, so the
                // string is imploded.
                Kind::Expression(_)
                    if matches!(
                        entry.id().as_str(),
                        "Expr.str.contains_any"
                            | "Expr.str.extract_many"
                            | "Expr.str.find_many"
                            | "Expr.bin.find_many"
                            | "Expr.str.replace_many"
                    ) && matches!(parameter.name(), "patterns" | "replace_with") =>
                {
                    expression_arg(col("s").implode(false))
                }
                // What is looked for among the elements of the sample's lists, which are integers.
                Kind::Expression(_) if matches!(parameter.role(), Role::Element | Role::Member) => {
                    expression_arg(lit(1))
                }
                // What Polars reads as a scalar, as the count of `top_k` and `bottom_k` and the
                // offset and the length of `slice`, is a numeric literal here, and Polars refuses a
                // column. A quantile is a single share from 0 to 1.
                Kind::Expression(_)
                    if parameter.scalar_form().is_some() && parameter.name() == "quantile" =>
                {
                    expression_arg(lit(0.5))
                }
                Kind::Expression(_) if parameter.scalar_form().is_some() => expression_arg(lit(1)),
                // The length or the count of characters of a `str` method is an integer.
                Kind::Expression(_) if parameter.role().is_a_count() => expression_arg(col("i")),
                Kind::Expression(_) if parameter.role() != Role::Plain => {
                    expression_arg(col(operand))
                }
                Kind::Expression(_) => expression_arg(col(column)),
                // A rolling quantile's share: the middle.
                Kind::Value(ValueType::Float) => Argument::Float(0.5),
                // The index of a field of the struct of the sample: its first.
                Kind::Value(ValueType::Integer) if parameter.name() == "item" => {
                    Argument::Integer(0)
                }
                // The one dimension that every column has: each of its values, inferred.
                Kind::Value(ValueType::Integer) if parameter.name() == "dimensions" => {
                    Argument::Integer(-1)
                }
                // `round_sig_figs`'s `digits`: any integer it takes will do.
                Kind::Value(ValueType::Integer) => Argument::Integer(2),
                // The name of a field of the struct of the sample: its first.
                Kind::Field => Argument::Field("x".to_owned()),
                // The windows of `rolling`: of two integers of `i`, which is sorted.
                Kind::Column if entry.id().as_str() == "Expr.rolling" => {
                    Argument::Columns(vec!["i".to_owned()])
                }
                Kind::Duration if entry.id().as_str() == "Expr.rolling" => {
                    Argument::Duration("2i".to_owned())
                }
                // `exclude`'s `columns`: a name the sample lacks, which leaves what it follows.
                Kind::Column => Argument::Columns(vec!["zz".to_owned()]),
                // The names that a struct of two fields, and a list of two values, are given.
                Kind::Value(ValueType::String)
                    if matches!(parameter.name(), "names" | "fields") =>
                {
                    many(vec![
                        Argument::String("a".to_owned()),
                        Argument::String("b".to_owned()),
                    ])
                }
                // The length of a window that follows a `Datetime`: a day.
                Kind::Duration => Argument::Duration("1d".to_owned()),
                // `strptime`'s `dtype`: the one it parses a string as, which is a `Date`, a
                // `Datetime` or a `Time` and no dtype that a column of strings has.
                Kind::Dtype if entry.id().as_str() == "Expr.str.strptime" => {
                    Argument::Dtype(DataType::Date)
                }
                // `bin.reinterpret`'s `dtype`: each value of the sample's bytes is one byte.
                Kind::Dtype if entry.id().as_str() == "Expr.bin.reinterpret" => {
                    Argument::Dtype(DataType::Int8)
                }
                // `cat.to`'s `dtype`: categories that hold the strings of the sample's `s`.
                Kind::Dtype if entry.id().as_str() == "Expr.cat.to" => {
                    Argument::Dtype(dtype_of("en"))
                }
                // `cast`'s `dtype`: the dtype the column has, which converts to itself.
                Kind::Dtype => Argument::Dtype(dtype_of(column)),
                // The path that every string reads as a JSON path: the value at the key `a`.
                Kind::Value(ValueType::String) if parameter.name() == "json_path" => {
                    Argument::String("$.a".to_owned())
                }
                // The format that every dtype of a date or a time takes.
                Kind::Value(ValueType::String) => Argument::String("iso".to_owned()),
                // A time zone Polars reads.
                Kind::TimeZone => Argument::TimeZone(Some("UTC".to_owned())),
                // A time unit that Polars counts a `Datetime` in: the first of the words.
                Kind::Choice(words) => Argument::Choice(words[0].to_owned()),
                // A pattern that every `str` method that takes one accepts: a group of `a`.
                Kind::Pattern => Argument::Pattern("(a)".to_owned()),
                // The Boolean a method is given that a step always gives: `reinterpret`'s `signed`.
                Kind::Boolean => Argument::Boolean(Some(true)),
                // The bins of a binning method: no breakpoint, which every orderable dtype takes,
                // or two bins, with no labels.
                Kind::Value(ValueType::AnyOrList) => match parameter.name() {
                    "intervals" => Argument::Many(Vec::new()),
                    "labels" => Argument::Boolean(Some(false)),
                    _ => Argument::Integer(2),
                },
                other => panic!("{} takes {other:?}", entry.id().as_str()),
            };
            let value = if matches!(value, Argument::Many(_)) {
                value
            } else if parameter.variadic() == Some(Variadic::Args)
                || parameter.shape() == Shape::Many
            {
                many(vec![value])
            } else {
                value
            };
            (parameter.name(), value)
        })
        .collect();
    // A code of no category is refused by the rows where `strict` is true, and the sample's
    // values are no codes of the sample's categories.
    if entry.id().as_str() == "Expr.cat.to" {
        given.push(("strict", Argument::Boolean(Some(false))));
    }
    // A replacement is refused where what it replaces holds a value twice, as the sample's
    // strings and Booleans do, and where it replaces too few values and gives no default, so
    // each is a scalar, one of the column and the one it is replaced by.
    if matches!(entry.id().as_str(), "Expr.replace" | "Expr.replace_strict") {
        given.retain(|(name, _)| !matches!(*name, "old" | "new"));
        given.push(("old", expression_arg(col(column).first())));
        given.push(("new", expression_arg(col(operand).first())));
        if entry.id().as_str() == "Expr.replace_strict" {
            given.push(("default", expression_arg(col(operand).first())));
        }
    }
    // The strings of the sample parse as no date, no `Datetime`, no `Time` and no integer: they are
    // given a format that parses none of them, and told that a string that does not parse is a
    // null, as the rows of a table decide whether it is.
    if matches!(
        entry.id().as_str(),
        "Expr.str.to_date"
            | "Expr.str.to_datetime"
            | "Expr.str.to_time"
            | "Expr.str.strptime"
            | "Expr.str.to_integer"
    ) {
        if entry.id().as_str() != "Expr.str.to_integer" {
            given.push(("format", Argument::String("%d".to_owned())));
        }
        given.push(("strict", Argument::Boolean(Some(false))));
    }
    // The strings of the sample and their bytes are in no encoding: a value that is not is a null,
    // as the rows of a table decide whether it is.
    if matches!(entry.id().as_str(), "Expr.str.decode" | "Expr.bin.decode") {
        given.push(("strict", Argument::Boolean(Some(false))));
    }
    // The sample's dates include one that is no business day, which a start date refuses at
    // execution unless it is rolled to the next one that is.
    if entry.id().as_str() == "Expr.dt.add_business_days" {
        given.push(("roll", Argument::Choice("forward".to_owned())));
    }
    // Python's `over` is refused without something to group or order by.
    if entry.id().as_str() == "Expr.over" {
        given.push(("partition_by", many(vec![expression_arg(col("s"))])));
    }
    Arguments::for_entry(entry, given).expect("arguments that fit")
}

fn built(entry: &Entry, column: &str, operand: &str) -> Expr {
    let Build::Expression(build) = builder_for(entry) else {
        panic!("{} is not an expression method", entry.id().as_str());
    };
    let receiver = match column {
        "l" if JOIN_STRINGS_OF.contains(&entry.id().as_str()) => "ls",
        "ar" if JOIN_STRINGS_OF.contains(&entry.id().as_str()) => "as",
        // The strings of `s` hold no JSON, which the rows of a table decide: `json_decode` reads
        // a column of the JSON `null`, which every dtype takes.
        "s" if entry.id().as_str() == "Expr.str.json_decode" => "js",
        other => other,
    };
    // `item` takes one value, which the rows of a table decide, so it follows the first value of
    // a column, and `list.item` a list of one element.
    let followed = match (entry.id().as_str(), receiver) {
        ("Expr.item", _) => col(receiver).first(),
        ("Expr.list.item", "l") => col(receiver).list().head(lit(1)),
        _ => col(receiver),
    };
    build(followed, &arguments_for(entry, column, operand)).expect("the method builds")
}

/// The columns that are tried as the operand of `entry` beside a receiver `column`: all of them
/// where it takes one, and otherwise `column`, which is no operand.
fn operands(entry: &Entry, column: &str) -> Vec<&'static str> {
    if takes_an_operand(entry) {
        columns()
            .into_iter()
            .map(|(name, _)| name)
            // Polars drops the test for NaN that `fill_nan` is made of where the value is the
            // expression it follows, as it drops the predicate of a condition whose two values
            // are one expression, so a column beside itself says nothing of what it accepts.
            .filter(|name| entry.id().as_str() != "Expr.fill_nan" || *name != column)
            .collect()
    } else {
        columns()
            .into_iter()
            .map(|(name, _)| name)
            .filter(|name| *name == column)
            .collect()
    }
}

/// What Polars says of `expr` on the sample: its dtype from the schema, which reads no data,
/// then the rows, which run it. A method whose schema says one dtype and whose rows give another
/// is not resolved: `sqrt` of a date says it is a `Date` and gives a `Float64`, which the tables of
/// allowed combinations refuse as they do any such call.
fn polars_resolves(expr: Expr) -> PolarsResult<DataType> {
    let frame = sample_with_more_dtypes().select([expr.alias("out")]);
    let dtype = frame
        .clone()
        .collect_schema()?
        .get("out")
        .expect("one column, out")
        .clone();
    let rows = frame.collect()?;
    let given = rows.column("out")?.dtype().clone();
    if given != dtype {
        return Err(PolarsError::SchemaMismatch(
            format!("the schema says {dtype} and the rows give {given}").into(),
        ));
    }
    Ok(dtype)
}

#[test]
fn polars_resolves_each_method_on_every_dtype_it_claims_to_accept() {
    let mut checked = 0;
    let mut refused = Vec::new();
    for entry in entries()
        .iter()
        .filter(|entry| entry.applies() == Applies::Expression)
    {
        for (column, groups) in &columns() {
            if *column == "ts" && TIME_ZONE_AWARE_ONLY.contains(&entry.id().as_str()) {
                continue;
            }
            if GIVE_SEVERAL_COLUMNS.contains(&entry.id().as_str()) {
                continue;
            }
            if accepted(entry.accepts(), groups) {
                let results: Vec<_> = operands(entry, column)
                    .into_iter()
                    .map(|operand| polars_resolves(built(entry, column, operand)))
                    .collect();
                if !results.iter().any(Result::is_ok) {
                    refused.push(format!(
                        "{} claims {:?} but Polars refuses it on {column}: {}",
                        entry.id().as_str(),
                        entry.accepts(),
                        first_line(results[0].as_ref().unwrap_err())
                    ));
                }
                checked += 1;
            }
        }
    }
    assert!(
        refused.is_empty(),
        "{} methods claim a dtype Polars refuses:\n{}",
        refused.len(),
        refused.join("\n")
    );
    assert!(checked > 100, "{checked} method and dtype pairs were built");
}

/// The first line of what Polars says.
fn first_line(error: &PolarsError) -> String {
    error
        .to_string()
        .lines()
        .next()
        .unwrap_or_default()
        .to_owned()
}

#[test]
fn polars_refuses_each_method_on_a_dtype_it_does_not_accept() {
    let mut refused = 0;
    let mut taken = Vec::new();
    for entry in entries().iter().filter(|entry| {
        entry.applies() == Applies::Expression
            && !PANICS_ON_OTHER_DTYPES.contains(&entry.id().as_str())
    }) {
        let unclaimed: Vec<&str> = columns()
            .into_iter()
            .filter(|(column, groups)| {
                !accepted(entry.accepts(), groups)
                    && !(TAKEN_OF_NESTED_VALUES.contains(&entry.id().as_str())
                        && matches!(*column, "l" | "ar" | "st"))
                    && !TAKEN_OF_ANY_DTYPE.contains(&entry.id().as_str())
                    && !REFUSED_THOUGH_TAKEN.contains(&(entry.id().as_str(), *column))
            })
            .map(|(column, _)| column)
            .collect();
        // One dtype the entry does not claim, where there is one in the table, and `Binary`, a
        // `Categorical` and an `Enum` where it does not claim those either.
        let asked = unclaimed
            .iter()
            .enumerate()
            .filter(|(at, column)| *at == 0 || matches!(**column, "bn" | "ct" | "en"));
        for (_, column) in asked {
            for operand in operands(entry, column) {
                let result = polars_resolves(built(entry, column, operand));
                if let Ok(dtype) = result {
                    taken.push(format!(
                        "{} does not claim {column}, which Polars resolves to {dtype:?} beside \
                         {operand}",
                        entry.id().as_str(),
                    ));
                }
            }
            refused += 1;
        }
    }
    assert!(taken.is_empty(), "{}", taken.join("\n"));
    assert!(refused >= 5, "{refused} methods were refused a dtype");
}

#[test]
fn the_dtypes_a_method_claims_are_those_the_documentation_names() {
    // The three examples of the review of the first part, by name: `dt.date` takes a Date and
    // `dt.time` a Time, which pass through unchanged, and `cum_max` takes strings and
    // Booleans.
    let resolves = |id: &str, column: &str| {
        let entry = dageist_catalog::entry(id).expect("an entry");
        polars_resolves(built(entry, column, column))
    };
    assert_eq!(resolves("Expr.dt.date", "d").unwrap(), DataType::Date);
    assert_eq!(resolves("Expr.dt.time", "tm").unwrap(), DataType::Time);
    assert_eq!(resolves("Expr.cum_max", "s").unwrap(), DataType::String);
    assert_eq!(resolves("Expr.cum_max", "b").unwrap(), DataType::Boolean);
    assert!(resolves("Expr.dt.date", "tm").is_err());
    assert!(resolves("Expr.dt.time", "d").is_err());
}
