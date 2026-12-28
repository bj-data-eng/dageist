//! The grids of this file hold to Polars each parse of a string into a `Date`, a `Datetime`, a
//! `Time`, a `Decimal` or an integer. They check that the walk and Polars both allow or both refuse
//! the step of each cell.
//!
//! The methods are six entries of `Expr.str`: `to_date`, `to_datetime`, `to_time` and `strptime`,
//! which parse a string as a temporal value by a `strftime` format, or by the format Polars infers
//! from the rows where none is given, and `to_decimal` and `to_integer`, which parse it as a
//! `Decimal` or an integer. `strptime` takes the dtype it makes and is, as Python writes it, one of
//! the other three; the grids hold it once for each of the three dtypes it makes, and for the
//! dtypes it refuses.
//!
//! Python refuses what it checks before Polars is asked: a `strptime` given a dtype that is none of
//! `Date`, `Datetime` and `Time`, and a decimal scale that is not an unsigned integer. Polars
//! refuses, whatever the values, a format of hours without minutes, seconds without hours or a
//! 12-hour clock without its meridiem, from `to_date` and `to_datetime` that are exact, a dtype
//! that is no integer dtype from `to_integer`, a base out of the range of `UInt32`, and a decimal
//! scale past the precision of 38 digits. The walk refuses a literal base below 2 or above 36,
//! which Polars refuses where it parses a string. A `Known` line holds what the rows decide: a
//! string that does not parse, and such a base read from a column.
//!
//! What the grids cross:
//!
//! - the receiver of each method: a column of every class and dtype of the world, lists, arrays and
//!   structs included, and how it is given: the column, its first value as a scalar, its first row
//!   and a literal of the class, with a format Polars parses and the parsing lenient;
//! - every context: those of the tables, a window that does not join and one that does, and a
//!   pivot's aggregate;
//! - the format of a temporal method: `None`, which leaves Polars to infer it, a set it parses of a
//!   date, a `Datetime` with and without an offset or a fractional second, a `Time` and a 12-hour
//!   clock, a set it refuses whatever the values, and strings that are no format, with strings that
//!   hold what the format reads, and `exact` both ways where the method has it;
//! - the time unit, the time zone and the word of `ambiguous` of a `Datetime`, the time zones being
//!   the framework's strings, with a format that holds an offset and one that holds none and one of
//!   each fractional second that sets the time unit;
//! - the dtype of `strptime` and of `to_integer`: every class of dtype the document writes, and a
//!   `Datetime` of each time unit and each time zone;
//! - the base of `to_integer`, as a column of every class in each form, as a literal at every edge
//!   of the integers given each dtype, as a float, a string and a Boolean literal, and as a null of
//!   each dtype, and each literal that is no null on a table with no rows too; the scale of
//!   `to_decimal` at every edge of the integers;
//! - each setting that is a Boolean or a choice, one at a time.
//!
//! Polars is asked as a step, in the rows of a table of three and of a table of zero rows, as the
//! tables count a combination. A cell is agreed on where the walk and Polars both allow it with the
//! dtype Polars gives at each part of it, or both refuse it, and the dtype of schema resolution is
//! compared even where the execution then fails.
//!
//! What the axes leave out, and why:
//!
//! - the settings, the formats, the time zones, the dtypes and the integers are crossed with a
//!   string column in a select only: a context does not read an argument differently, and the grid
//!   of every context crosses each method with a format it parses;
//! - they are crossed with the string column of the world, and with the forms that read it, only
//!   where the string is the one the cell sets: the grid of the receivers crosses every class;
//! - the formats are crossed with the temporal methods only: the two numeric methods read none;
//! - a time zone with a name the database does not hold is crossed by the grids of the time zone
//!   parameter kind, which hold what the resolver says of each string.

use dageist_catalog::Entry;
use dageist_catalog::allowed::Outer;
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Scale, Verdicts};
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{self, call, column, expression_from, many, then};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::timezones;
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{NamedFrom, Series, df};
use serde_json::{Map, Value, json};

use super::rolling::{ExpressionContext, Form, KEYS, NO_CLASS, given, known_unbuildable, select};

/// What a string method makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Makes {
    Date,
    Datetime,
    Time,
    Decimal,
    Integer,
}

/// A string method: an entry of the catalogue, and for `strptime` the dtype it is given.
#[derive(Debug, Clone)]
struct Method {
    id: &'static str,
    /// The dtype word `strptime` is given.
    dtype: Option<&'static str>,
    makes: Makes,
}

impl Method {
    /// The entry of the catalogue, where it holds it.
    fn entry(&self) -> Option<&'static Entry> {
        dageist_catalog::entry(self.id)
    }

    /// Whether the entry reads a format.
    fn has_format(&self) -> bool {
        matches!(self.makes, Makes::Date | Makes::Datetime | Makes::Time)
    }

    /// Whether the entry takes `exact`, which Python's `to_time` does not.
    fn has_exact(&self) -> bool {
        matches!(self.makes, Makes::Date | Makes::Datetime)
    }

    /// The format a call is given where a cell does not vary it, which parses the strings of the
    /// sample.
    fn base_format(&self) -> Option<&'static str> {
        match self.makes {
            Makes::Date => Some("%Y-%m-%d"),
            Makes::Datetime => Some("%Y-%m-%d %H:%M:%S"),
            Makes::Time => Some("%H:%M:%S"),
            Makes::Decimal | Makes::Integer => None,
        }
    }

    /// The label of the method as an axis writes it.
    fn label(&self) -> String {
        self.dtype.map_or_else(
            || self.id.to_owned(),
            |dtype| format!("{} {dtype}", self.id),
        )
    }
}

/// The methods, each with what it makes: `strptime` for the three dtypes it makes.
const METHODS: [(&str, Option<&str>, Makes); 8] = [
    ("Expr.str.to_date", None, Makes::Date),
    ("Expr.str.to_datetime", None, Makes::Datetime),
    ("Expr.str.to_time", None, Makes::Time),
    ("Expr.str.strptime", Some("Date"), Makes::Date),
    ("Expr.str.strptime", Some("Datetime(us)"), Makes::Datetime),
    ("Expr.str.strptime", Some("Time"), Makes::Time),
    ("Expr.str.to_decimal", None, Makes::Decimal),
    ("Expr.str.to_integer", None, Makes::Integer),
];

/// Every method as an axis named `name`, with `keep` of them.
fn methods(name: &'static str, keep: impl Fn(&Method) -> bool) -> Choices<Method> {
    let mut axis = Choices::new(name);
    for (id, dtype, makes) in METHODS {
        let method = Method { id, dtype, makes };
        axis = if keep(&method) {
            axis.with(method.label(), method)
        } else {
            axis.leave_out(
                method.label(),
                "the grid crosses what the method reads; the other grids of the file hold the rest",
            )
        };
    }
    axis
}

/// The arguments a call is given where a cell varies nothing: the format that parses the strings of
/// the world's column, which are no `Datetime` strings, as no more than a null, so that no row
/// decides it, `strict` unset where the method has it, and what the method needs.
fn base_arguments(method: &Method) -> Map<String, Value> {
    let mut arguments = Map::new();
    if let Some(format) = method.base_format() {
        arguments.insert("format".to_owned(), doc::string(format));
        arguments.insert("strict".to_owned(), doc::boolean(false));
    }
    if method.makes == Makes::Integer {
        arguments.insert("strict".to_owned(), doc::boolean(false));
    }
    if method.makes == Makes::Decimal {
        arguments.insert("scale".to_owned(), doc::integer(2));
    }
    if let Some(dtype) = method.dtype {
        arguments.insert("dtype".to_owned(), doc::dtype(&document_word(dtype)));
    }
    arguments
}

/// The word a document writes for the dtype a grid labels `label`: a `Datetime` of a time unit and
/// a time zone is labelled `Datetime(us)` or `Datetime(us, UTC)`, and a document writes its
/// parameters by name.
fn document_word(label: &str) -> String {
    let Some(inner) = label
        .strip_prefix("Datetime(")
        .and_then(|rest| rest.strip_suffix(')'))
    else {
        return label.to_owned();
    };
    let (unit, zone) = inner
        .split_once(", ")
        .map_or((inner, None), |(unit, zone)| (unit, Some(zone)));
    format!(
        "Datetime(time_unit='{unit}', time_zone={})",
        zone.map_or_else(|| "None".to_owned(), |zone| format!("'{zone}'"))
    )
}

/// A format a temporal method parses, or is refused, and the string that holds what it parses.
#[derive(Debug, Clone)]
struct Format {
    /// What the call is given: `None` leaves Polars to infer it from the rows.
    string: Option<&'static str>,
    /// A string that holds what the format parses, for a method that makes a `Date`, a `Datetime`
    /// and a `Time`.
    sample: [&'static str; 3],
}

impl Format {
    const fn same(string: Option<&'static str>, sample: &'static str) -> Self {
        Self {
            string,
            sample: [sample; 3],
        }
    }

    /// The string of the rows for a method that makes `makes`.
    fn sample_for(&self, makes: Makes) -> &'static str {
        match makes {
            Makes::Date => self.sample[0],
            Makes::Datetime => self.sample[1],
            Makes::Time => self.sample[2],
            Makes::Decimal | Makes::Integer => self.sample[0],
        }
    }
}

/// What a format is, for the group a quick run keeps one of. What the code reads one way or another
/// is a group of its own, so that no spelling of it is thinned away: each spelling of a fractional
/// second, which sets the time unit; each spelling of an offset, which sets the time zone; each
/// flag, `k`, `l`, `P` and `%%` of the check of the hours; the formats that stand for others, which
/// Polars expands; and each format that holds no year.
fn kind_of_format(label: &str) -> String {
    let coarse = match label {
        "none" => "none, which Polars infers",
        "%Y-%m-%d" | "%d/%m/%Y" | "%y%m%d" => "a date",
        "%b %d %Y" | "%B %d %Y" => "a date with the name of a month",
        "%Y-%m-%d %H:%M:%S" | "%Y-%m-%dT%H:%M:%S" | "%Y-%m-%d %H:%M" => {
            "a datetime with no offset and no fraction"
        }
        "%I:%M %p" | "%Y-%m-%d %I:%M:%S %p" => "a 12-hour clock with its meridiem",
        "%H" | "%M" | "%I" | "%H:%S" | "%Y-%m-%d %H" | "%M:%p" => {
            "an hour or a minute without the other, which Polars refuses"
        }
        "%S" | "%Y-%m-%d %S" | "%p" => {
            "seconds without hours, or a meridiem without a 12-hour clock, which Polars refuses"
        }
        "%I:%M" | "%Y %I:%M" => "a 12-hour clock without its meridiem, which Polars refuses",
        "empty" | "abc" | "%Q" | "%" | "%%" | "%Y-%m-%d%" => {
            "a string that is no format, which the rows decide"
        }
        // What the code reads one way or another: its own group.
        other => return other.to_owned(),
    };
    coarse.to_owned()
}

/// Every format a temporal method is given, as an axis named `name`: what Polars parses, what it
/// refuses whatever the values and strings that are no format. A quick run keeps one of each group,
/// where a group is what the code reads alike, as [`kind_of_format`] says.
fn formats(name: &'static str) -> Choices<Format> {
    all_formats(name).one_of_each(
        Scale::of_run(),
        "format group: none, a date, a datetime with no offset or fraction, a clock, each way \
         Polars refuses a format and a string that is no format, each spelling of a fraction, of \
         an offset, of a flag and of a format Polars expands, and each format that holds no year, \
         which the code reads one way or another",
        |label, _| kind_of_format(label),
    )
}

/// Every format of [`formats`], none thinned, for a grid that names the formats it keeps.
fn all_formats(name: &'static str) -> Choices<Format> {
    let date = "2020-01-31";
    let datetime = "2020-01-31 10:00:00";
    let clock = "10:00:00";
    let list: [(&'static str, Format); 65] = [
        (
            "none",
            Format {
                string: None,
                sample: [date, datetime, clock],
            },
        ),
        ("%Y-%m-%d", Format::same(Some("%Y-%m-%d"), date)),
        ("%d/%m/%Y", Format::same(Some("%d/%m/%Y"), "31/01/2020")),
        ("%F", Format::same(Some("%F"), date)),
        ("%D", Format::same(Some("%D"), "01/31/20")),
        ("%y%m%d", Format::same(Some("%y%m%d"), "200131")),
        ("%b %d %Y", Format::same(Some("%b %d %Y"), "Jan 31 2020")),
        (
            "%B %d %Y",
            Format::same(Some("%B %d %Y"), "January 31 2020"),
        ),
        (
            "%Y-%m-%d %H:%M:%S",
            Format::same(Some("%Y-%m-%d %H:%M:%S"), datetime),
        ),
        (
            "%Y-%m-%dT%H:%M:%S",
            Format::same(Some("%Y-%m-%dT%H:%M:%S"), "2020-01-31T10:00:00"),
        ),
        ("%F %T", Format::same(Some("%F %T"), datetime)),
        (
            "%Y-%m-%d %H:%M",
            Format::same(Some("%Y-%m-%d %H:%M"), "2020-01-31 10:00"),
        ),
        (
            "%Y-%m-%d %H:%M:%S%.f",
            Format::same(Some("%Y-%m-%d %H:%M:%S%.f"), "2020-01-31 10:00:00.123"),
        ),
        (
            "%Y-%m-%d %H:%M:%S%.3f",
            Format::same(Some("%Y-%m-%d %H:%M:%S%.3f"), "2020-01-31 10:00:00.123"),
        ),
        (
            "%Y-%m-%d %H:%M:%S%3f",
            Format::same(Some("%Y-%m-%d %H:%M:%S%3f"), "2020-01-31 10:00:00123"),
        ),
        (
            "%Y-%m-%d %H:%M:%S%.9f",
            Format::same(
                Some("%Y-%m-%d %H:%M:%S%.9f"),
                "2020-01-31 10:00:00.123456789",
            ),
        ),
        (
            "%Y-%m-%d %H:%M:%S%9f",
            Format::same(Some("%Y-%m-%d %H:%M:%S%9f"), "2020-01-31 10:00:00123456789"),
        ),
        (
            "%Y-%m-%d %H:%M:%S%z",
            Format::same(Some("%Y-%m-%d %H:%M:%S%z"), "2020-01-31 10:00:00+0100"),
        ),
        (
            "%Y-%m-%d %H:%M:%S%:z",
            Format::same(Some("%Y-%m-%d %H:%M:%S%:z"), "2020-01-31 10:00:00+01:00"),
        ),
        (
            "%Y-%m-%d %H:%M:%S%#z",
            Format::same(Some("%Y-%m-%d %H:%M:%S%#z"), "2020-01-31 10:00:00+01"),
        ),
        ("%H:%M:%S", Format::same(Some("%H:%M:%S"), clock)),
        ("%H:%M", Format::same(Some("%H:%M"), "10:00")),
        ("%T", Format::same(Some("%T"), clock)),
        ("%R", Format::same(Some("%R"), "10:00")),
        ("%I:%M %p", Format::same(Some("%I:%M %p"), "10:00 AM")),
        (
            "%Y-%m-%d %I:%M:%S %p",
            Format::same(Some("%Y-%m-%d %I:%M:%S %p"), "2020-01-31 10:00:00 AM"),
        ),
        ("%H", Format::same(Some("%H"), "10")),
        ("%M", Format::same(Some("%M"), "30")),
        ("%I", Format::same(Some("%I"), "10")),
        ("%H:%S", Format::same(Some("%H:%S"), "10:30")),
        (
            "%Y-%m-%d %H",
            Format::same(Some("%Y-%m-%d %H"), "2020-01-31 10"),
        ),
        ("%-H:%S", Format::same(Some("%-H:%S"), "10:30")),
        ("%M:%p", Format::same(Some("%M:%p"), "30:AM")),
        ("%S", Format::same(Some("%S"), "30")),
        (
            "%Y-%m-%d %S",
            Format::same(Some("%Y-%m-%d %S"), "2020-01-31 30"),
        ),
        ("%p", Format::same(Some("%p"), "AM")),
        ("%P", Format::same(Some("%P"), "am")),
        ("%I:%M", Format::same(Some("%I:%M"), "10:30")),
        ("%l:%M", Format::same(Some("%l:%M"), "10:30")),
        ("%Y %I:%M", Format::same(Some("%Y %I:%M"), "2020 10:30")),
        ("empty", Format::same(Some(""), date)),
        ("abc", Format::same(Some("abc"), "abc")),
        ("%Q", Format::same(Some("%Q"), date)),
        ("%", Format::same(Some("%"), date)),
        ("%%", Format::same(Some("%%"), "%")),
        ("%%H", Format::same(Some("%%H"), "%H")),
        ("%Y-%m-%d%", Format::same(Some("%Y-%m-%d%"), date)),
        // What the check of the hours reads with a flag, `k`, `l` and `P`, and is read in.
        ("%-H:%M", Format::same(Some("%-H:%M"), "10:30")),
        ("%_H:%M", Format::same(Some("%_H:%M"), "10:30")),
        ("%_M", Format::same(Some("%_M"), "30")),
        ("%k:%M", Format::same(Some("%k:%M"), "10:30")),
        ("%I:%M %P", Format::same(Some("%I:%M %P"), "10:30 am")),
        // The other spellings of an offset, and the format that is the whole of one.
        (
            "%Y-%m-%d %H:%M:%S%::z",
            Format::same(
                Some("%Y-%m-%d %H:%M:%S%::z"),
                "2020-01-31 10:00:00+01:00:00",
            ),
        ),
        (
            "%Y-%m-%d %H:%M:%S%:::z",
            Format::same(Some("%Y-%m-%d %H:%M:%S%:::z"), "2020-01-31 10:00:00+01"),
        ),
        ("%+", Format::same(Some("%+"), "2020-01-31T10:00:00+01:00")),
        // A format that holds no year, which Polars reads with its own parser as the first of
        // January of the year 1 where it reads it at all, and with a day of the year.
        ("%m-%d", Format::same(Some("%m-%d"), "01-31")),
        ("%d", Format::same(Some("%d"), "31")),
        ("%b %d", Format::same(Some("%b %d"), "Jan 31")),
        (
            "%H:%M:%S%9f",
            Format::same(Some("%H:%M:%S%9f"), "10:00:00123456789"),
        ),
        (
            "%H:%M:%S%3f",
            Format::same(Some("%H:%M:%S%3f"), "10:00:00123"),
        ),
        (
            "%H:%M:%S%.9f",
            Format::same(Some("%H:%M:%S%.9f"), "10:00:00.123456789"),
        ),
        (
            "%H:%M:%S%.3f",
            Format::same(Some("%H:%M:%S%.3f"), "10:00:00.123"),
        ),
        (
            "%H:%M:%S%.f",
            Format::same(Some("%H:%M:%S%.f"), "10:00:00.123"),
        ),
        ("%j", Format::same(Some("%j"), "031")),
        ("%Y%j", Format::same(Some("%Y%j"), "2020031")),
    ];
    let mut axis = Choices::new(name);
    for (label, format) in list {
        axis = axis.with(label, format);
    }
    axis
}

/// The calls of the temporal methods for the grid of the formats, as an axis named `name`: each
/// with `exact` set each way where it takes it, and with its default where it takes none.
fn format_calls(name: &'static str) -> Choices<(Method, Option<bool>)> {
    let mut axis = Choices::new(name);
    for (_, method) in methods("method", |method| method.has_format()).iter() {
        if method.has_exact() {
            for exact in [true, false] {
                axis = axis.with(
                    format!("{} exact {exact}", method.label()),
                    (method.clone(), Some(exact)),
                );
            }
        } else {
            axis = axis.with(method.label(), (method.clone(), None));
        }
    }
    axis
}

/// What a cell asks: one call of a string method, in a context, on a string column.
#[derive(Debug, Clone)]
struct Spec {
    method: Method,
    arguments: Map<String, Value>,
    /// The string the string column holds, where the cell sets it.
    sample: Option<String>,
    receiver: Column,
    form: Form,
    /// The base of `to_integer` where it is given as a column, and how it is given.
    base: Option<(Column, Form)>,
    /// Whether the table of the cell holds its columns and no row.
    no_rows: bool,
    expression_context: ExpressionContext,
}

/// The first expression of the cell: the column, its first value as a scalar, its first row or a
/// literal; where the cell sets the string, a literal is that string.
fn receiver_of(spec: &Spec) -> Result<(Value, Vec<Value>), String> {
    if let (Form::Literal, Some(sample), Some(dageist_catalog::allowed::Representative::String)) =
        (spec.form, &spec.sample, spec.receiver.class)
    {
        return Ok((Written::String(sample.clone()).call(None), Vec::new()));
    }
    given(
        &spec.receiver,
        spec.form,
        spec.expression_context,
        "as the receiver",
    )
}

/// The expression the cell asks.
fn expression(spec: &Spec) -> Result<Value, String> {
    let (root, mut methods) = receiver_of(spec)?;
    let mut arguments = spec.arguments.clone();
    if let Some((base, form)) = &spec.base {
        let (base_start, base_methods) =
            given(base, *form, spec.expression_context, "as the base")?;
        arguments.insert("base".to_owned(), expression_from(base_start, base_methods));
    }
    methods.push(call(spec.method.id, Value::Object(arguments)));
    Ok(expression_from(root, methods))
}

/// The case of the cell: the expression in its context, on a table of the columns the cell holds.
fn case_of(spec: &Spec) -> Result<Case, String> {
    let held = expression(spec)?;
    let mut labels = vec![spec.receiver.label.as_str()];
    if let Some((base, _)) = &spec.base {
        labels.push(base.label.as_str());
    }
    let mut working = World::get().of(&labels);
    if let (Some(string), Some(dageist_catalog::allowed::Representative::String)) =
        (&spec.sample, spec.receiver.class)
    {
        let values: Vec<Option<&str>> = vec![Some(string.as_str()), None, Some(string.as_str())];
        working
            .with_column(Series::new(spec.receiver.name.as_str().into(), values).into())
            .map_err(|error| format!("the string cannot be set: {error}"))?;
    }
    if spec.no_rows {
        working = working.clear();
    }
    match spec.expression_context {
        ExpressionContext::Context(context) => contexts::at(context, held, working),
        ExpressionContext::Window | ExpressionContext::WindowThatJoins => {
            let mut over = json!({ "partition_by": many(vec![column("k")]) });
            if spec.expression_context == ExpressionContext::WindowThatJoins {
                over["mapping_strategy"] = json!({ "choice": "join" });
            }
            Case::of_step(
                "LazyFrame.select",
                json!({ "exprs": many(vec![then(held, [call("Expr.over", over)])]) }),
                working,
                Connections::new(),
            )
        }
        ExpressionContext::PivotAggregate => Case::of_step(
            "LazyFrame.pivot",
            json!({
                "on": { "columns": ["k"] },
                "on_columns": { "table": "on_k" },
                "index": { "columns": ["n"] },
                "values": { "columns": [spec.receiver.name] },
                "aggregate_function": held,
            }),
            working,
            Connections::new().table("on_k", df!("k" => ["a", "b"]).expect("the values")),
        ),
    }
}

fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Execution)
        .with_the_empty_table()
        .with_dtypes_beyond_the_rows()
        .cannot_tell(|_| true)
}

fn receivers() -> Choices<Column> {
    World::get().columns_of_run("receiver")
}

/// The string column of the world, as the one receiver of the grids that cross the arguments.
fn string_receiver() -> Choices<Column> {
    Choices::of(
        "receiver",
        [("String", World::get().column("String").clone())],
    )
    .leave_out(
        "every other class",
        "a string method takes a string and no other class, whatever its arguments: the grid of \
         the receivers crosses every class",
    )
}

/// The forms of the string column that the grids of the arguments cross: all four, the literal
/// being the string the cell sets where it sets one.
fn forms() -> Choices<Form> {
    Form::axis("form")
}

/// One cell of the grids.
#[derive(Default)]
struct Point {
    method: Option<Method>,
    arguments: Map<String, Value>,
    sample: Option<String>,
    receiver: Option<Column>,
    form: Option<Form>,
    base: Option<(Column, Form)>,
    no_rows: bool,
    expression_context: Option<ExpressionContext>,
}

impl Point {
    fn spec(&self) -> Result<Spec, String> {
        Ok(Spec {
            method: self.method.clone().ok_or("no method")?,
            arguments: self.arguments.clone(),
            sample: self.sample.clone(),
            receiver: self.receiver.clone().ok_or("no receiver")?,
            form: self.form.ok_or("no form")?,
            base: self.base.clone(),
            no_rows: self.no_rows,
            expression_context: self.expression_context.unwrap_or_else(select),
        })
    }

    /// The method is the one given, with the arguments it is given where a cell varies nothing, and
    /// the strings of its rows a `Date`, a `Datetime` or a `Time` that the base format parses.
    fn call(&mut self, method: &Method) {
        self.method = Some(method.clone());
        self.arguments = base_arguments(method);
        self.sample = match method.makes {
            Makes::Date => Some("2020-01-31".to_owned()),
            Makes::Datetime => Some("2020-01-31 10:00:00".to_owned()),
            Makes::Time => Some("10:00:00".to_owned()),
            Makes::Decimal | Makes::Integer => None,
        };
    }

    fn set(&mut self, parameter: &str, value: Value) {
        self.arguments.insert(parameter.to_owned(), value);
    }

    /// The format the call is given, and the string of the rows that holds what it parses.
    fn format(&mut self, format: &Format) {
        let makes = self
            .method
            .as_ref()
            .map_or(Makes::Date, |method| method.makes);
        self.arguments.remove("format");
        if let Some(string) = format.string {
            self.set("format", doc::string(string));
        }
        self.sample = Some(format.sample_for(makes).to_owned());
    }
}

fn judged(point: &Point, question: &Question) -> Judged<Outcome> {
    let spec = point.spec();
    let held = spec
        .as_ref()
        .is_ok_and(|spec| spec.expression_context == select());
    let case = spec.and_then(|spec| case_of(&spec));
    let held_to_polars = case
        .as_ref()
        .ok()
        .filter(|_| held)
        .map(unit_and_zone_polars_gives);
    let judged = question.judge(case);
    match (judged.outcome(), held_to_polars.flatten()) {
        (Outcome::BothAllow, Some(difference)) => Judged::new(Outcome::DtypeDiffers(difference)),
        _ => judged,
    }
}

/// Where the walk and Polars give a different dtype to what a parse of strings makes, in the
/// words of how: the class the grid holds a dtype to does not tell a time unit or a time zone
/// apart, so the dtype the call makes is held to the dtype Polars resolves for it, as its name says
/// it, where both allow the step.
fn unit_and_zone_polars_gives(case: &Case) -> Option<String> {
    let step = &case.document.steps()[0];
    let dageist_engine_contract::Value::List(items) = step.call().argument("exprs")? else {
        return None;
    };
    let dageist_engine_contract::Value::Expression(expression) = items.first()? else {
        return None;
    };
    let made = expression.methods().last()?;
    let claimed = dageist_catalog::call::parsed_dtype(made, dageist_polars_fuzz::entry_of(made))?;
    let no_tables = |_: &str| None;
    let planned = dageist_polars_fuzz::panics::watch(|| {
        dageist_polars_fuzz::ask::resolve_schema(
            step,
            0,
            &case.working,
            dageist_polars_fuzz::ask::Connected::tables(&no_tables),
        )
    })
    .ok()??;
    let dageist_polars_fuzz::ask::Said::Dtype(_, said, _) =
        planned.traces.last()?.methods.last()?
    else {
        return None;
    };
    let claimed = dageist_catalog::allowed::dtype_name(&claimed);
    (claimed != *said).then(|| format!("the call makes {claimed}, Polars resolves {said}"))
}

/// Why the grids that cross the arguments stand in a select only.
const SELECT_ONLY_ARGUMENTS: &str = "every argument is crossed in a select only: a context does \
     not read an argument differently, except that Polars may not evaluate a call in a context, \
     and the refusals of the formats, the dtypes and the integers are Polars' or Python's, in \
     every context; the grid of every context crosses each method with a format it parses";

/// The grid of every class of receiver in every form, for each method with its base arguments.
fn receivers_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("string-conversion-receivers")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(methods("method", |_| true), |point, method| {
            point.call(method);
        })
        .axis(receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(forms(), |point, form| point.form = Some(*form))
        .judge(|point| judged(point, &question))
}

/// The grid of every context, for each method with its base arguments, over a string column and an
/// integer column, which the grid of the receivers tells from every other class.
fn contexts_grid() -> Verdicts<Outcome> {
    let question = question();
    let receivers = Choices::of(
        "receiver",
        [
            ("String", World::get().column("String").clone()),
            ("Int64", World::get().column("Int64").clone()),
        ],
    )
    .leave_out(
        "every other class",
        "a context does not read the class of a receiver: the grid of the receivers crosses every \
         class, and here the class of strings and one that is no string stand for the others",
    );
    Grid::<Point>::new("string-conversion-contexts")
        .axis(
            ExpressionContext::axis("context"),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(methods("method", |_| true), |point, method| {
            point.call(method);
        })
        .axis(receivers, |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(forms(), |point, form| point.form = Some(*form))
        .judge(|point| judged(point, &question))
}

/// Whether a context is a join's key, on the left or nested in it.
fn is_a_join_key(expression_context: &ExpressionContext) -> bool {
    matches!(expression_context, ExpressionContext::Context(context) if context.outer() == Outer::JoinLeft)
}

/// The grid of a temporal method given no format, in each context of a join's key: the one spelling
/// the grid of every context does not cross there, for it gives each method the format that parses
/// its strings. Polars reads a format it is not given from the first value it meets, which is no
/// elementwise call, and refuses it in a join's key.
fn join_keys_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("string-conversion-join-keys")
        .axis(
            ExpressionContext::axis("context").keep_unless(|_, expression_context| {
                (!is_a_join_key(expression_context)).then(|| {
                    "a context that is no join's key: only a join's key refuses a call that reads \
                     no format, as the grid of the formats holds it where the call stands in a \
                     select"
                        .to_owned()
                })
            }),
            |point, expression_context| point.expression_context = Some(*expression_context),
        )
        .axis(methods("method", Method::has_format), |point, method| {
            point.call(method);
        })
        .axis(
            all_formats("format").keep_unless(|label, _| {
                (label != "none").then(|| {
                    "the formats a call is given are crossed in a select only: a context does not \
                     read a format differently, and the grid of every context holds a join's key \
                     with the format that parses the strings"
                        .to_owned()
                })
            }),
            |point, format| point.format(format),
        )
        .axis(string_receiver(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(forms(), |point, form| point.form = Some(*form))
        .judge(|point| judged(point, &question))
}

/// The grid of every format of a temporal method, with the string that holds what it parses, and
/// `exact` set each way where the method takes it.
fn formats_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("string-conversion-formats")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(format_calls("call"), |point, (method, exact)| {
            point.call(method);
            if let Some(exact) = exact {
                point.set("exact", doc::boolean(*exact));
            }
        })
        .axis(formats("format"), |point, format| point.format(format))
        .axis(string_receiver(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(forms(), |point, form| point.form = Some(*form))
        .judge(|point| judged(point, &question))
}

/// The time units `to_datetime` is given, as the words of the choice, and `None`.
fn units() -> Choices<Option<&'static str>> {
    Choices::of(
        "time unit",
        [
            ("none", None),
            ("ns", Some("ns")),
            ("us", Some("us")),
            ("ms", Some("ms")),
        ],
    )
}

/// The words of `ambiguous`.
fn ambiguous_words() -> Choices<Option<&'static str>> {
    Choices::of(
        "ambiguous",
        [
            ("none", None),
            ("raise", Some("raise")),
            ("earliest", Some("earliest")),
            ("latest", Some("latest")),
            ("null", Some("null")),
        ],
    )
}

/// The time zones a `Datetime` is given: `None`, and the framework's time-zone strings at the run's
/// scale.
fn zones() -> Choices<Option<String>> {
    let mut axis = Choices::new("time zone").with("none", None);
    for (label, text) in timezones::time_zone_strings().iter() {
        axis = axis.with(label, Some(text.clone()));
    }
    for left in timezones::time_zone_strings().left_out() {
        axis = axis.leave_out(left.label.clone(), left.reason.clone());
    }
    axis
}

/// The formats a `Datetime` is parsed by that its time unit and time zone depend on, or that Polars
/// parses with no year: each spelling of a fractional second and of an offset, `None`, a format
/// with no offset, one that stands for others, and the formats that hold no year, whose `Datetime`
/// the time unit nanoseconds cannot hold. They are the formats of [`all_formats`], none of them
/// thinned.
const DATETIME_FORMATS: [&str; 31] = [
    "none",
    "%Y-%m-%d %H:%M:%S",
    "%F %T",
    "%Y-%m-%d %H:%M:%S%.f",
    "%Y-%m-%d %H:%M:%S%.3f",
    "%Y-%m-%d %H:%M:%S%3f",
    "%Y-%m-%d %H:%M:%S%.9f",
    "%Y-%m-%d %H:%M:%S%9f",
    "%Y-%m-%d %H:%M:%S%z",
    "%Y-%m-%d %H:%M:%S%:z",
    "%Y-%m-%d %H:%M:%S%#z",
    "%Y-%m-%d %H:%M:%S%::z",
    "%Y-%m-%d %H:%M:%S%:::z",
    "%+",
    "%H:%M:%S",
    "%H:%M",
    "%T",
    "%R",
    "%m-%d",
    "%d",
    "%b %d",
    "%H:%M:%S%9f",
    "%H:%M:%S%3f",
    "%H:%M:%S%.9f",
    "%H:%M:%S%.3f",
    "%H:%M:%S%.f",
    "%j",
    "%Y%j",
    "%y%m%d",
    "%D",
    "%Y-%m-%d",
];

fn datetime_formats() -> Choices<Format> {
    all_formats("format").keep_unless(|label, _| {
        (!DATETIME_FORMATS.contains(&label)).then(|| {
            "the time unit and the time zone of a Datetime depend on a fractional second and an \
             offset in the format, on `None` and on a year: the grid of the formats crosses the \
             others"
                .to_owned()
        })
    })
}

/// The grid of the time unit, the time zone and the word of `ambiguous` of a `Datetime`, with each
/// format that sets the time unit or the time zone.
fn datetimes_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("string-conversion-datetimes")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            methods("method", |method| method.id == "Expr.str.to_datetime"),
            |point, method| point.call(method),
        )
        .axis(datetime_formats(), |point, format| point.format(format))
        .axis(units(), |point, unit| {
            if let Some(unit) = unit {
                point.set("time_unit", doc::choice(unit));
            }
        })
        .axis(
            Choices::of("exact", [("not given", None), ("false", Some(false))]),
            |point, exact| {
                if let Some(exact) = exact {
                    point.set("exact", doc::boolean(*exact));
                }
            },
        )
        .axis(zones(), |point, zone| {
            if let Some(zone) = zone {
                point.set("time_zone", json!({ "time_zone": zone }));
            }
        })
        .axis(ambiguous_words(), |point, word| {
            if let Some(word) = word {
                point.set("ambiguous", doc::choice(word));
            }
        })
        .axis(string_receiver(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(
            Choices::of("form", [("a column", Form::Column)]).leave_out(
                "every other form",
                "the form of a receiver does not change what a time unit, a time zone or a word of \
                 ambiguous reads: the grid of the formats crosses every form",
            ),
            |point, form| point.form = Some(*form),
        )
        .judge(|point| judged(point, &question))
}

/// The dtypes `strptime` and `to_integer` are given: every class of dtype a document writes, and a
/// `Datetime` of each time unit and each time zone, whose words a class does not hold. A quick run
/// keeps one of each group of class, each class of `Datetime` and each `Datetime` of its own.
fn dtype_words(name: &'static str) -> Choices<String> {
    let mut axis = Choices::new(name);
    for (label, word) in literals::dtype_words().iter() {
        if let Some(word) = word {
            axis = axis.with(label, word.clone());
        }
    }
    for word in [
        "Datetime(ms)",
        "Datetime(ns)",
        "Datetime(ms, UTC)",
        "Datetime(ns, UTC)",
        "Datetime(us, Europe/Berlin)",
        "Datetime(us, Etc/GMT-1)",
    ] {
        axis = axis.with(word, document_word(word));
    }
    for left in literals::dtype_words().left_out() {
        axis = axis.leave_out(left.label.clone(), left.reason.clone());
    }
    for (label, _) in dageist_polars_fuzz::world::dtypes_without_a_class() {
        if !label.starts_with("Datetime") {
            axis = axis.leave_out(
                label,
                "the tables have no class of the dtype, so no call is told of it (#237)",
            );
        }
    }
    axis.one_of_each(
        Scale::of_run(),
        "dtype group of class, each Datetime class its own",
        |label, _| {
            if label.starts_with("Datetime") || label == "Date" || label == "Time" {
                label.to_owned()
            } else {
                dageist_polars_fuzz::axes::dtype_group_of_run(
                    dageist_catalog::allowed::Representative::from_name(label)
                        .unwrap_or(dageist_catalog::allowed::Representative::Null),
                )
                .to_owned()
            }
        },
    )
}

/// The grid of the dtype `strptime` is given, with a format of a date, a `Datetime`, a `Datetime`
/// with an offset and a `Time`, and of the dtype `to_integer` is given, with each of its
/// strictness.
fn dtypes_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("string-conversion-dtypes")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            methods("method", |method| {
                method.id == "Expr.str.strptime" && method.dtype == Some("Date")
                    || method.id == "Expr.str.to_integer"
            }),
            |point, method| point.call(method),
        )
        .axis(dtype_words("dtype"), |point, word| {
            point.set("dtype", doc::dtype(word));
        })
        .axis(
            all_formats("format").keep_unless(|label, _| {
                (!matches!(
                    label,
                    "%Y-%m-%d"
                        | "%Y-%m-%d %H:%M:%S"
                        | "%Y-%m-%d %H:%M:%S%z"
                        | "%H:%M:%S"
                        | "%m-%d"
                        | "%H:%M:%S%9f"
                        | "%H:%M:%S%.9f"
                        | "%j"
                ))
                .then(|| {
                    "the dtype does not read the format: the grid of the formats crosses every \
                     format, and this one the dates, the Datetimes, the Time and the formats that \
                     hold no year, which a Datetime in nanoseconds cannot hold"
                        .to_owned()
                })
            }),
            |point, format| {
                // `to_integer` reads no format: the strings of its rows are integers in base 10.
                if point.method.as_ref().is_some_and(Method::has_format) {
                    point.format(format);
                }
            },
        )
        .axis(string_receiver(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(forms(), |point, form| point.form = Some(*form))
        .judge(|point| judged(point, &question))
}

/// How the base of `to_integer` is given.
#[derive(Debug, Clone)]
enum Base {
    /// Not given: Python's 10.
    Absent,
    /// A literal and the dtype it is given.
    Literal(Written, Option<String>),
    /// A column of the world, in a form.
    Column(Column, Form),
}

/// The integers a base is refused or read differently at, each side of each bound: negative; 0 and
/// 1, below the first base Polars parses an integer in; 2 and 36, its first and last; 37; and the
/// edges of 32 bits. A quick run keeps them all, whatever else it thins.
const BASE_EDGES: [i64; 8] = [-1, 0, 1, 2, 36, 37, 4_294_967_295, 4_294_967_296];

/// The literals a base is given: the framework's edges of the integers at the run's scale, and the
/// edges of a base, which that thinning may drop.
fn base_literals() -> Vec<(String, Written)> {
    let mut literals: Vec<(String, Written)> = literals::of_run(literals::edge_integers(), 4)
        .iter()
        .map(|(label, written)| (label.to_owned(), written.clone()))
        .collect();
    for number in BASE_EDGES {
        let written = Written::Integer(number);
        if !literals.iter().any(|(_, held)| *held == written) {
            literals.push((written.label(), written));
        }
    }
    literals
}

/// The literals a base is given whose value is no integer, each without an explicit dtype and with
/// the dtype of its own value: a float that truncates to no base and one that truncates to 36, the
/// first string past the bases and the last one in them, and `True`, which casts to 1.
fn base_literals_of_no_integer() -> [(Written, &'static str); 5] {
    [
        (Written::Float(1.5), "Float64"),
        (Written::Float(36.9), "Float64"),
        (Written::String("36".to_owned()), "String"),
        (Written::String("37".to_owned()), "String"),
        (Written::Boolean(true), "Boolean"),
    ]
}

/// Every way the base is given, as an axis named `name`: not given, a literal at every edge of the
/// integers and of a base beside the framework's dtypes, a float, a string and a Boolean literal,
/// a null of each class and a column of every class in each form.
fn bases(name: &'static str) -> Choices<Base> {
    let mut axis = Choices::new(name).with("not given", Base::Absent);
    for (label, written) in base_literals() {
        for (word_label, word) in literals::dtype_words_of_run().iter() {
            axis = axis.with(
                format!("{label} as {word_label}"),
                Base::Literal(written.clone(), word.clone()),
            );
        }
    }
    for (written, own) in base_literals_of_no_integer() {
        for word in [None, Some(own.to_owned())] {
            let label = format!(
                "{} as {}",
                written.label(),
                word.as_deref().unwrap_or("none")
            );
            axis = axis.with(label, Base::Literal(written.clone(), word));
        }
    }
    for (label, word) in literals::dtype_words_of_run().iter() {
        if word.is_some() {
            axis = axis.with(
                format!("null as {label}"),
                Base::Literal(Written::Null, word.clone()),
            );
        }
    }
    axis = axis.with("null", Base::Literal(Written::Null, None));
    for (label, column) in World::get().columns_of_run("base").iter() {
        for (form_label, form) in Form::axis("form").iter() {
            axis = axis.with(
                format!("{label} {form_label}"),
                Base::Column(column.clone(), *form),
            );
        }
    }
    axis
}

/// The grid of the base of `to_integer`.
fn bases_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("string-conversion-bases")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            methods("method", |method| method.makes == Makes::Integer),
            |point, method| point.call(method),
        )
        .axis(bases("base"), |point, base| match base {
            Base::Absent => {}
            Base::Literal(written, word) => {
                point.set("base", written.expression(word.as_deref()));
            }
            Base::Column(column, form) => point.base = Some((column.clone(), *form)),
        })
        .axis(string_receiver(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(
            Choices::of("form", [("a column", Form::Column)]).leave_out(
                "every other form",
                "the form of the receiver does not change what a base is read as: the grid of the \
                 receivers crosses every form",
            ),
            |point, form| point.form = Some(*form),
        )
        .judge(|point| judged(point, &question))
}

/// The grid of each literal base of `to_integer` on a table with no rows, where Polars parses no
/// string.
fn literal_bases_on_no_rows_grid() -> Verdicts<Outcome> {
    let question = question();
    let mut literals = Choices::new("base");
    for (label, base) in bases("base").iter() {
        if let Base::Literal(written, word) = base
            && *written != Written::Null
        {
            literals = literals.with(label, (written.clone(), word.clone()));
        }
    }
    let literals = literals.leave_out(
        "no base, a null and a column of every class",
        "a base that is no literal holds what the rows hold, which a table with no rows gives \
         nothing of: the grid of the bases crosses them on a table of three rows",
    );
    Grid::<Point>::new("string-conversion-literal-bases-on-no-rows")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            methods("method", |method| method.makes == Makes::Integer),
            |point, method| {
                point.call(method);
                point.no_rows = true;
            },
        )
        .axis(literals, |point, (written, word)| {
            point.set("base", written.expression(word.as_deref()));
        })
        .axis(string_receiver(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(
            Choices::of("form", [("a column", Form::Column)]).leave_out(
                "every other form",
                "the form of the receiver does not change what a base is read as: the grid of the \
                 receivers crosses every form",
            ),
            |point, form| point.form = Some(*form),
        )
        .judge(|point| judged(point, &question))
}

/// The settings of the methods, as an axis named `name`: each parameter that is a Boolean, a choice
/// or an integer at the framework's edges, one at a time, but for the format, which the grid of the
/// formats crosses.
fn settings(name: &'static str) -> Choices<(Method, String, Map<String, Value>)> {
    let mut axis = Choices::new(name);
    for (_, method) in methods("method", |_| true).iter() {
        let Some(entry) = method.entry() else {
            // The cell is built from the method alone, and is unbuildable where the catalogue lacks
            // the entry.
            axis = axis.with(
                format!("{} defaults", method.label()),
                (method.clone(), "defaults".to_owned(), Map::new()),
            );
            continue;
        };
        for setting in axes::settings(entry, None).expect("settings of a method a grid can give") {
            if setting.label.starts_with("format ") || setting.label.starts_with("dtype ") {
                continue;
            }
            let given = setting
                .arguments
                .as_object()
                .cloned()
                .expect("the arguments of a call");
            axis = axis.with(
                format!("{} {}", method.label(), setting.label),
                (method.clone(), setting.label.clone(), given),
            );
        }
        if method.makes == Makes::Decimal {
            // The edges of the integers hold none between 3 and 126, where the precision of the
            // decimal `to_decimal` makes ends: the scale at it and just past it.
            for scale in [38, 39] {
                let mut given = Map::new();
                given.insert("scale".to_owned(), doc::integer(scale));
                axis = axis.with(
                    format!("{} scale {scale}", method.label()),
                    (method.clone(), format!("scale {scale}"), given),
                );
            }
        }
    }
    axis
}

/// The grid of each setting of each method that is a Boolean, a choice or an integer.
fn settings_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("string-conversion-settings")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(settings("setting"), |point, (method, _, given)| {
            point.call(method);
            for (parameter, value) in given {
                // A needed parameter is given what the grid gives it, but for the dtype of a
                // method that makes a time, which it is told.
                if parameter == "dtype" && method.dtype.is_some() {
                    continue;
                }
                if parameter == "dtype" && method.makes == Makes::Integer {
                    continue;
                }
                point.set(parameter, value.clone());
            }
        })
        .axis(string_receiver(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(forms(), |point, form| point.form = Some(*form))
        .judge(|point| judged(point, &question))
}

/// What the walk and Polars say apart, which each test names as it settles it.
fn known() -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
    known.extend(
        [
            Known::new(
                Kind::CannotTellPolarsAllows,
                Pattern::new().one_of("receiver", NO_CLASS),
                "the tables have no class for Categorical or Enum, so the walk cannot tell \
                 what a call gives of one or whether it accepts one, and does not offer it (#237)",
            )
            .saying("is not known"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new()
                    .one_of("context", KEYS)
                    .one_of("form", ["a scalar", "a literal"])
                    .is("receiver", "Int64"),
                "a key that is wholly a scalar, a literal or the first value of a column, is taken \
                 whole by Polars whatever methods it holds, as a sort key or an order key of a \
                 window, and is not evaluated: the walk refuses a parse of strings of such a \
                 key that is an integer by what it refuses at execution (the limit of a key that \
                 is wholly a scalar)",
            ),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("context", "pivot aggregate"),
                "Polars accepts an expression with one value per row of its group as a pivot's \
                 aggregate. The walk refuses it: stricter by design",
            )
            .saying("rule pivot-aggregate-gives-one-value"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("form", "the first row"),
                "the first row is a scalar on every table that has a row, which Polars broadcasts \
                 to the rows of the others or accepts as a scalar. The walk reads it as a count \
                 that the data decide, neither a scalar nor one value per row: stricter by design",
            )
            .saying_one_of(&[
                "rule values-meet-in-count",
                "neither 1 nor the height of the table, cannot end in",
            ]),
        ]
        .map(Known::shared),
    );
    // Outcomes of a release build alone: a build that checks overflow panics where this one wraps.
    if cfg!(not(debug_assertions)) {
        known.extend(known_nanosecond_datetimes_of_no_year());
    }
    known
}

/// The formats of the grids that hold no year, made only of the directives the rule
/// `nanosecond-moment-has-a-year` lists.
const FORMATS_OF_NO_YEAR: [&str; 9] = [
    "%H:%M:%S",
    "%H:%M",
    "%R",
    "%T",
    "%b %d",
    "%d",
    "%m-%d",
    "%H:%M:%S%3f",
    "%H:%M:%S%9f",
];

/// What the walk and Polars say apart where an exact parse into a `Datetime` in nanoseconds has a
/// format with no year, in a release build of Polars: the cells of the grids of the dtypes of
/// `strptime`, of the formats and of the time units, each by the axes it has. Every line is shared,
/// as each names the axes of one grid.
fn known_nanosecond_datetimes_of_no_year() -> Vec<Known<Kind>> {
    let reason = "Polars parses a format with no year with its own parser, as the first of January \
         of the year 1, which a `Datetime` in nanoseconds cannot hold, and the walk refuses an \
         exact parse of it by the rule `nanosecond-moment-has-a-year`, where the time unit is \
         the one given, the dtype of `strptime` or the fraction `%9f`; Polars multiplies the \
         `Datetime` into nanoseconds without checking it, which a build that does not check \
         overflow, as a release does not, wraps round 64 bits to a `Datetime` near the year \
         1754, with no error, in the in-memory engine and the streaming engine, in every time \
         zone and word of `ambiguous`, where a build that checks overflow panics (a Polars bug \
         candidate, #292)";
    let said = "rule nanosecond-moment-has-a-year";
    [
        Pattern::new()
            .contains_one_of("method", ["Expr.str.strptime"])
            .starts("dtype", "Datetime(ns")
            .one_of("format", FORMATS_OF_NO_YEAR),
        Pattern::new()
            .is("call", "Expr.str.to_datetime exact true")
            .is("format", "%H:%M:%S%9f"),
        Pattern::new()
            .is("method", "Expr.str.to_datetime")
            .is("exact", "not given")
            .is("time unit", "ns")
            .one_of("format", FORMATS_OF_NO_YEAR),
        Pattern::new()
            .is("method", "Expr.str.to_datetime")
            .is("exact", "not given")
            .is("time unit", "none")
            .is("format", "%H:%M:%S%9f"),
    ]
    .map(|pattern| {
        Known::new(Kind::WalkRefusesOnly, pattern, reason)
            .saying(said)
            .shared()
    })
    .into()
}

#[test]
fn every_receiver_of_a_string_parse_is_what_polars_says() {
    receivers_grid().assert_agree(&known(), 1_000);
}

#[test]
fn a_string_parse_is_what_polars_says_in_every_context() {
    contexts_grid().assert_agree(&known(), 2_400);
}

/// What the grid of a join's key says apart: Polars refuses a key that reads its format from the
/// column's rows, at the schema resolution of the join.
fn known_join_keys() -> Vec<Known<Kind>> {
    let mut known = known();
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("context", ["join_left", "join_left > condition.value"])
                .is("form", "a column")
                .is("format", "none"),
            "a parse of strings to a Date, a Datetime or a Time that is given no format reads \
             its format from the first value it meets of a string column, which is no elementwise \
             call, and Polars refuses it as the key of a join, or as the value of a condition in \
             one, whatever the rows, where the walk allows it: the walk has no rule for it yet \
             (#421)",
        )
        .saying("elementwise"),
    );
    known
}

#[test]
fn a_parse_given_no_format_in_a_join_key_is_what_polars_says() {
    join_keys_grid().assert_agree(&known_join_keys(), 100);
}

#[test]
fn every_format_of_a_parse_into_a_temporal_dtype_is_what_polars_says() {
    formats_grid().assert_agree(&known(), 1_800);
}

/// What the grid of the `Datetime`s says apart: a `Datetime` of a format Polars infers is made in
/// the selector of every time zone, which the walk refuses and Polars lets stand where the call is
/// not strict.
fn known_temporals() -> Vec<Known<Kind>> {
    let mut known = known();
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("method", "Expr.str.to_datetime")
                .is("format", "none")
                .is("time zone", "the selector")
                .one_of("ambiguous", ["earliest", "latest"]),
            "the walk refuses the selector as the time zone of strings parsed by a format Polars \
             infers, as it refuses it beside a format with no offset, and Polars does not where \
             the call is not strict: it makes every Datetime null, whatever the strings, in the \
             in-memory and the streaming engine where the word of `ambiguous` is earliest or \
             latest, and with another word in its in-memory engine only, where its streaming \
             engine refuses; the strictness and the word decide it, and not the rows, and the \
             naive Datetimes give nothing to read: stricter by design",
        )
        .saying("rule time-zone-is-valid"),
    );
    known
}

#[test]
fn every_time_unit_time_zone_and_ambiguous_of_a_datetime_is_what_polars_says() {
    datetimes_grid().assert_agree(&known_temporals(), 40_000);
}

#[test]
fn every_dtype_of_strptime_and_of_to_integer_is_what_python_and_polars_say() {
    dtypes_grid().assert_agree(&known(), 1_000);
}

/// The labels of the bases a line of the grids of the bases is scoped by.
struct BaseLabels {
    /// An integer literal given a float dtype that rounds it to a value no `i64` holds.
    past_i64_as_a_float: Vec<String>,
    /// An integer literal given the dtype Date or Time, or a negative one given UInt128, which
    /// the catalogue builds by casting it strictly.
    cast_by_the_build: Vec<String>,
    /// A numeric literal without an explicit dtype.
    without_dtype: Vec<String>,
    /// A literal that Polars casts to a base below 2 or above 36, where it casts it.
    no_base: Vec<String>,
    /// A null of a dtype, or a column of nulls.
    nulls: Vec<String>,
    /// A column of the world given as a column, its first value or its first row, whose values
    /// the walk does not read.
    columns: Vec<String>,
}

/// Whether the float dtype labelled `word` rounds `number` to a value that no `i64` holds: a
/// Float16 rounds a magnitude of 65,520 or more to infinity, and a Float32 or a Float64 rounds
/// 2^63 - 1 to 2^63.
fn rounds_past_i64(number: i64, word: &str) -> bool {
    const PAST_I64: f64 = 9_223_372_036_854_775_808.0;
    match word {
        "Float16" => number.unsigned_abs() >= 65_520,
        "Float32" => f64::from(number as f32) >= PAST_I64,
        "Float64" => number as f64 >= PAST_I64,
        _ => false,
    }
}

/// Whether the integer that Polars casts a literal base to, where it casts one, is below 2 or
/// above 36: a float is truncated toward zero, a string is parsed, and a Boolean, written or made
/// by the dtype labelled `word`, is 0 or 1.
fn is_no_base(written: &Written, word: Option<&str>) -> bool {
    let integer = match written {
        Written::Boolean(_) => return true,
        Written::Integer(_) if word == Some("Boolean") => return true,
        Written::Integer(number) => Some(*number as f64),
        Written::Float(number) => Some(number.trunc()),
        Written::String(string) => string.parse::<i64>().ok().map(|number| number as f64),
        Written::Null => None,
    };
    integer.is_some_and(|integer| !(2.0..=36.0).contains(&integer))
}

fn base_labels() -> BaseLabels {
    let mut labels = BaseLabels {
        past_i64_as_a_float: Vec::new(),
        cast_by_the_build: Vec::new(),
        without_dtype: Vec::new(),
        no_base: Vec::new(),
        nulls: Vec::new(),
        columns: Vec::new(),
    };
    for (label, base) in bases("base").iter() {
        if let Base::Column(_, form) = base
            && *form != Form::Literal
        {
            labels.columns.push(label.to_owned());
        }
        if let Base::Literal(written, word) = base
            && is_no_base(written, word.as_deref())
        {
            labels.no_base.push(label.to_owned());
        }
        match base {
            Base::Literal(Written::Integer(number), Some(word))
                if rounds_past_i64(*number, word) =>
            {
                labels.past_i64_as_a_float.push(label.to_owned());
            }
            Base::Literal(Written::Integer(number), Some(word))
                if word == "Date" || word == "Time" || (word == "UInt128" && *number < 0) =>
            {
                labels.cast_by_the_build.push(label.to_owned());
            }
            Base::Literal(Written::Integer(_) | Written::Float(_), None) => {
                labels.without_dtype.push(label.to_owned());
            }
            Base::Literal(Written::Null, _) => labels.nulls.push(label.to_owned()),
            Base::Column(column, _) if column.label == "Null" => {
                labels.nulls.push(label.to_owned())
            }
            _ => {}
        }
    }
    labels
}

/// What both grids of the bases say apart: the value of a base literal that the walk reads no
/// integer of, and a numeric literal without an explicit dtype.
fn known_literal_bases(labels: &BaseLabels) -> Vec<Known<Kind>> {
    let mut known = known();
    known.extend([
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("method", "Expr.str.to_integer")
                .one_of("base", &labels.past_i64_as_a_float),
            "Polars casts the base strictly to UInt32 and refuses an integer literal that its \
             float dtype rounds to a value no i64 holds, as Float16 rounds a large one to \
             infinity and Float32 and Float64 round 2^63 - 1 to 2^63; the walk reads no integer \
             there and allows it (#225)",
        )
        .saying("failed in column 'literal'"),
        Known::new(
            Kind::BuildRefusesOnly,
            Pattern::new()
                .is("method", "Expr.str.to_integer")
                .one_of("base", &labels.cast_by_the_build),
            "the catalogue builds a literal with an explicit dtype by casting its value strictly, \
             as Python's `lit` does, and refuses the step when a Date, a Time or a UInt128 cannot \
             hold the value; the walk reads no integer of it and allows it (#225)",
        )
        .saying("failed in column 'literal'"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .is("method", "Expr.str.to_integer")
                .one_of("base", &labels.without_dtype),
            "a numeric base literal without an explicit dtype takes the dtype of the other \
             operand. Beside a string, the walk leaves that dtype unknown, so that it cannot tell \
             whether the tables allow a base of it that is in range (#227)",
        )
        .saying("the dtype of an argument of `Expr.str.to_integer` is not known"),
    ]);
    known
}

/// What the grid of the bases says apart: beside what both grids say, what the rows decide and a
/// null.
fn known_bases() -> Vec<Known<Kind>> {
    let labels = base_labels();
    let mut known = known_literal_bases(&labels);
    known.extend([
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("method", "Expr.str.to_integer")
                .one_of("base", &labels.columns),
            "Polars refuses a base below 2 or above 36 when it parses a string. A base read from \
             a column is a value of each row, which the walk does not read: it reads the base as \
             the integer 10, which the tables measure, and the rows decide it",
        )
        .saying("called with invalid base"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("method", "Expr.str.to_integer")
                .one_of("base", &labels.nulls),
            "the tables measure a base of a dtype as a value of it, the base 1 of a Boolean, which \
             is no base, an integer cast to the Null dtype, a Categorical or an Enum and a `Binary` \
             cast to a base, which fail, where a null has no value and Polars accepts it as a base \
             (#228)",
        )
        .saying_one_of(&[
            "called with invalid base",
            "conversion from `i64` to `null` failed",
            "casting from i64 to cat is not supported",
            "casting from i64 to enum is not supported",
            "casting from BinaryView to",
        ]),
    ]);
    known
}

/// What the grid of the literal bases on a table with no rows says apart: beside what both grids
/// say, the rule's refusal of a base that Polars takes there.
fn known_literal_bases_on_no_rows() -> Vec<Known<Kind>> {
    let labels = base_labels();
    let mut known = known_literal_bases(&labels);
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("method", "Expr.str.to_integer")
                .one_of("base", &labels.no_base),
            "Polars parses no string of a table with no rows, and takes a literal base below 2 \
             or above 36 that a UInt32 holds there. The walk refuses it whatever the rows, as it \
             is wrong whatever the strings are: stricter by design",
        )
        .saying("rule integer-base-is-in-range"),
    );
    known
}

#[test]
fn every_base_of_to_integer_is_what_polars_says() {
    bases_grid().assert_agree(&known_bases(), 240);
}

#[test]
fn every_literal_base_of_to_integer_on_no_rows_is_what_polars_says() {
    literal_bases_on_no_rows_grid().assert_agree(&known_literal_bases_on_no_rows(), 40);
}

#[test]
fn every_setting_of_a_string_parse_is_what_python_and_polars_say() {
    settings_grid().assert_agree(&known(), 400);
}
