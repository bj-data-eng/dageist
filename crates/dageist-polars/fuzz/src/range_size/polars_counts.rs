//! The guard's count for a row, held to the count of values that Polars gives. Each test asks
//! Polars of combinations of the forms of a bound, or of a `num_samples`, with values of the other
//! parameters of a range entry. The forms are literals, columns, `polars.len()`, `polars.date`,
//! `polars.datetime`, `polars.time`, an integer literal cast to an integer dtype as a
//! `num_samples`, and literals and columns followed by each call of [`SUBSETS`], which are crossed
//! with a small part of the other axes. A call can also omit a parameter that has a default. Of the
//! dtypes, time units, time zones, datetimes, intervals and steps, each axis takes some values.
//!
//! The axes leave out:
//!
//! - `List`, `Array`, `Struct`, `Categorical`, `Enum` and `Binary` values, a `Null` column and a
//!   NaN or an infinite float: where one would set a count, Polars refuses it, gives a null of it
//!   or panics, as on a `Struct` bound of `time_ranges`, so there is no count to compare;
//! - a call of [`SUBSETS`] that keeps no value of a one-row table, such as `head` of `0`, which
//!   gives no row;
//! - tables of more than one row: the guard takes the least and the greatest value of a column,
//!   which hold the bounds of each row;
//! - how often a call is evaluated, by which [`past_what_is_asked`] multiplies the count for a row,
//!   and which the unit tests hold.
//!
//! No test here asks the guard whether to ask Polars. The values on the axes of each set bound what
//! each of its combinations can make, so that no question makes more than [`MOST_ASKED`] values.
//! The comment of each set holds the arithmetic.

use polars::prelude::{
    AnyValue, Column, DataFrame, DataType, Engine, IntoColumn, NamedFrom, PlSmallStr, Series,
};
use serde_json::{Map, Value, json};

use super::*;
use crate::ask;
use crate::doc::{self, call, column, document, expression_from, integer_literal, many, step};

/// The most values that a question of these tests makes.
const MOST_ASKED: usize = 10_000;

const MICROSECOND: i128 = 1_000;
const MILLISECOND: i128 = 1_000_000;
const MINUTE: i128 = 60 * SECOND;

/// The `Decimal` dtype of a column of these tests.
const DECIMAL: &str = "Decimal(10, 1)";

const EPOCH: (i64, i64, i64) = (1970, 1, 1);
const EVE_OF_EPOCH: (i64, i64, i64) = (1969, 12, 31);
const NEW_YEAR: (i64, i64, i64) = (2024, 1, 1);

/// The nanoseconds since the Unix epoch of `nanos` after the midnight that begins `date`.
fn at(date: (i64, i64, i64), nanos: i128) -> i128 {
    let (year, month, day) = date;
    days_from_civil(year.into(), month.into(), day.into()) * DAY + nanos
}

/// One way of writing a parameter, and `None` where it is not given.
#[derive(Clone)]
struct Form {
    name: String,
    argument: Option<Value>,
}

/// The values of one parameter.
struct Axis {
    parameter: &'static str,
    choices: Vec<Form>,
}

fn axis(parameter: &'static str, choices: Vec<Form>) -> Axis {
    Axis { parameter, choices }
}

/// The argument of each of `words`, as `written` writes it, and first no argument.
fn words(words: &[&str], written: fn(&str) -> Value) -> Vec<Form> {
    std::iter::once(absent())
        .chain(words.iter().map(|word| Form {
            name: (*word).to_owned(),
            argument: Some(written(word)),
        }))
        .collect()
}

fn intervals(texts: &[&str]) -> Vec<Form> {
    words(texts, |text| json!({ "duration": text }))
}

fn closed() -> Axis {
    axis("closed", words(&["left", "right", "none"], doc::choice))
}

fn absent() -> Form {
    Form {
        name: "not given".to_owned(),
        argument: None,
    }
}

fn form(name: String, root: Value) -> Form {
    Form {
        name,
        argument: Some(expression_from(root, Vec::new())),
    }
}

/// An integer literal without a dtype.
fn plain(number: i64) -> Form {
    Form {
        name: format!("{number}"),
        argument: Some(integer_literal(number)),
    }
}

fn untyped(value: Value) -> Form {
    form(
        value.to_string(),
        call("polars.lit", json!({ "value": value })),
    )
}

fn literal(value: Value, dtype: &str) -> Form {
    form(
        format!("lit {value} {dtype}"),
        call(
            "polars.lit",
            json!({ "value": value, "dtype": doc::dtype(dtype) }),
        ),
    )
}

fn datetime_dtype(unit: &str, zone: &str) -> String {
    format!("Datetime(time_unit='{unit}', time_zone={zone})")
}

/// The ticks of `unit` since the Unix epoch of the datetime `nanoseconds` after it.
fn ticks(nanoseconds: i128, unit: &str) -> Value {
    let tick = match unit {
        "ns" => 1,
        "us" => MICROSECOND,
        _ => MILLISECOND,
    };
    let ticks = nanoseconds.div_euclid(tick);
    json!({ "integer": i64::try_from(ticks).expect("a datetime near the epoch or in this century") })
}

/// A `Datetime` literal of `unit`, in `zone` as Python writes it.
fn stamp(nanoseconds: i128, unit: &str, zone: &str) -> Form {
    literal(ticks(nanoseconds, unit), &datetime_dtype(unit, zone))
}

/// `polars.datetime` of the day `date` and `nanos` after its midnight, to the microsecond.
fn made_datetime(
    date: (i64, i64, i64),
    nanos: i128,
    time_unit: Option<&str>,
    time_zone: Option<&str>,
) -> Form {
    let microseconds = i64::try_from(nanos / MICROSECOND).expect("a time of the day");
    let seconds = microseconds / 1_000_000;
    let mut arguments = json!({
        "year": integer_literal(date.0),
        "month": integer_literal(date.1),
        "day": integer_literal(date.2),
        "hour": integer_literal(seconds / 3_600),
        "minute": integer_literal(seconds / 60 % 60),
        "second": integer_literal(seconds % 60),
        "microsecond": integer_literal(microseconds % 1_000_000),
    });
    if let Some(unit) = time_unit {
        arguments["time_unit"] = doc::choice(unit);
    }
    if let Some(zone) = time_zone {
        arguments["time_zone"] = json!({ "time_zone": zone });
    }
    form(
        format!("datetime {date:?} +{microseconds}us {time_unit:?} {time_zone:?}"),
        call("polars.datetime", arguments),
    )
}

fn made_date(date: (i64, i64, i64)) -> Form {
    form(
        format!("date {date:?}"),
        call(
            "polars.date",
            json!({
                "year": integer_literal(date.0),
                "month": integer_literal(date.1),
                "day": integer_literal(date.2),
            }),
        ),
    )
}

fn made_time(microseconds: i64) -> Form {
    let seconds = microseconds / 1_000_000;
    form(
        format!("time +{microseconds}us"),
        call(
            "polars.time",
            json!({
                "hour": integer_literal(seconds / 3_600),
                "minute": integer_literal(seconds / 60 % 60),
                "second": integer_literal(seconds % 60),
                "microsecond": integer_literal(microseconds % 1_000_000),
            }),
        ),
    )
}

/// `base`, a literal or a column, followed by each call of [`SUBSETS`], with arguments that keep
/// the one value of a one-row table.
fn followed_by_a_subset(base: &Form) -> Vec<Form> {
    SUBSETS
        .iter()
        .map(|entry| {
            let arguments = match *entry {
                "Expr.head" | "Expr.limit" | "Expr.tail" => json!({ "n": integer_literal(1) }),
                "Expr.slice" => {
                    json!({ "offset": integer_literal(0), "length": integer_literal(1) })
                }
                _ => json!({}),
            };
            Form {
                name: format!("{} then {entry}", base.name),
                argument: base
                    .argument
                    .clone()
                    .map(|held| doc::then(held, [call(entry, arguments)])),
            }
        })
        .collect()
}

/// The literal `value` of `dtype` and a column of it, each followed by each call of [`SUBSETS`].
fn subsets(columns: &mut Columns, value: Value, dtype: &str) -> Vec<Form> {
    let mut forms = followed_by_a_subset(&literal(value.clone(), dtype));
    forms.extend(followed_by_a_subset(&columns.column(value, dtype)));
    forms
}

/// `made`, a form of a constructor, with its part `part` written as the float `value`.
fn with_float_part(mut made: Form, part: &str, value: f64) -> Form {
    let argument = made.argument.as_mut().expect("an argument");
    argument["expression"]["root"]["arguments"][part] = doc::float_literal(value);
    made.name = format!("{}, {part}={value}", made.name);
    made
}

/// The columns that the forms of a set name: those of the working table, and those of a connected
/// table, each of one row.
struct Columns {
    working: Vec<Column>,
    connected: Vec<Column>,
}

/// The column `name` of the one value `value` cast to `dtype`.
fn one_value(name: &str, value: &Value, dtype: &str) -> Column {
    let name = PlSmallStr::from(name);
    let series = match value
        .as_object()
        .and_then(|value| value.iter().next())
        .map(|(kind, inner)| (kind.as_str(), inner))
    {
        Some(("integer", number)) => Series::new(name, [number.as_i64().expect("an integer")]),
        Some(("float", number)) => Series::new(name, [number.as_f64().expect("a float")]),
        Some(("boolean", boolean)) => Series::new(name, [boolean.as_bool().expect("a Boolean")]),
        Some(("string", text)) => Series::new(name, [text.as_str().expect("a string")]),
        _ => panic!("no value of a column: {value}"),
    };
    // A document writes no `Decimal`, which a column of a table can have.
    let dtype = if dtype == DECIMAL {
        DataType::Decimal(10, 1)
    } else {
        let dtype = DocumentDtype::parse(dtype, asked_policy()).expect("a dtype");
        try_to_polars_dtype(dtype.as_dtype()).expect("a dtype of Polars")
    };
    series.strict_cast(&dtype).expect("a cast").into_column()
}

impl Columns {
    fn new() -> Self {
        // The tables have one row whether or not a set names a column.
        let one = || vec![Series::new("row".into(), [0_i64]).into_column()];
        Self {
            working: one(),
            connected: one(),
        }
    }

    /// A column of the working table.
    fn column(&mut self, value: Value, dtype: &str) -> Form {
        let name = format!("c{}", self.working.len());
        self.working.push(one_value(&name, &value, dtype));
        Form {
            name: format!("column {value} {dtype}"),
            argument: Some(column(&name)),
        }
    }

    /// A column of the working table whose name a column of the connected table has too.
    fn namesake(&mut self, held: (Value, &str), other: (Value, &str)) -> Form {
        let name = format!("c{}", self.working.len());
        self.working.push(one_value(&name, &held.0, held.1));
        self.connected.push(one_value(&name, &other.0, other.1));
        Form {
            name: format!(
                "column {} {}, beside one of {} {}",
                held.0, held.1, other.0, other.1
            ),
            argument: Some(column(&name)),
        }
    }

    fn tables(&self) -> (DataFrame, DataFrame) {
        let table = |columns: &[Column]| DataFrame::new(1, columns.to_vec()).expect("a table");
        (table(&self.working), table(&self.connected))
    }
}

/// The guard's count of the values that one row of `entry` given `arguments` makes.
fn guard_count(entry: &str, arguments: &Value, tables: &Tables<'_>) -> Option<u128> {
    match entry {
        "polars.int_ranges" => integers(arguments, tables),
        "polars.linear_spaces" => samples(arguments, tables),
        _ => temporal(entry, arguments, tables),
    }
}

/// The count of values that Polars gives in the one row of `entry` given `arguments` on `working`,
/// or `None` where it gives no table.
fn polars_count(entry: &str, arguments: &Value, working: &DataFrame) -> Option<usize> {
    let range = expression_from(call(entry, arguments.clone()), Vec::new());
    let text = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![range]) }),
    )]);
    let document = Document::read(&text, asked_policy()).expect("a document");
    let step = &document.steps()[0];
    let none = |_: &str| None;
    let asked = crate::panics::watch(|| {
        let connected = ask::Connected::tables(&none);
        ask::collect_unguarded(Engine::Auto, step, 0, working, connected, 2)
    });
    let frame = asked.ok()?.ok()?;
    let column = frame.columns().first().expect("the column of the range");
    Some(match column.get(0).expect("the one row") {
        AnyValue::List(values) | AnyValue::Array(values, _) => values.len(),
        AnyValue::Null => 0,
        other => panic!("no list of a row: {other:?}"),
    })
}

/// What the questions of a test came to.
#[derive(Default)]
struct Asked {
    questions: usize,
    answered: usize,
    most: usize,
    low: Vec<String>,
}

impl Asked {
    /// Asks Polars of every combination of `axes` for `entry`, and holds the guard's count of each
    /// that Polars answers. A combination that the guard cannot read is held back whole.
    fn cross(&mut self, entry: &str, columns: &Columns, axes: &[Axis]) {
        let (working, connected) = columns.tables();
        let frames = [&working, &connected];
        let tables = Tables::of(&frames, &[]);
        let combinations = axes.iter().map(|axis| axis.choices.len()).product();
        for index in 0..combinations {
            let mut rest: usize = index;
            let mut arguments = Map::new();
            let mut names = Vec::new();
            for axis in axes {
                let choice = &axis.choices[rest % axis.choices.len()];
                rest /= axis.choices.len();
                if let Some(argument) = &choice.argument {
                    arguments.insert(axis.parameter.to_owned(), argument.clone());
                    names.push(format!("{}={}", axis.parameter, choice.name));
                }
            }
            let arguments = Value::Object(arguments);
            self.questions += 1;
            let Some(made) = polars_count(entry, &arguments, &working) else {
                continue;
            };
            self.answered += 1;
            self.most = self.most.max(made);
            if let Some(counted) = guard_count(entry, &arguments, &tables)
                && counted < made as u128
            {
                self.low.push(format!(
                    "{}: the guard counts {counted}, Polars makes {made}",
                    names.join(", ")
                ));
            }
        }
    }

    fn holds(&self, entry: &str) {
        eprintln!(
            "{entry}: {} questions, {} answered, at most {} values",
            self.questions, self.answered, self.most
        );
        assert!(self.most > 1, "no question of {entry} made a range");
        assert!(self.most <= MOST_ASKED, "a question made {}", self.most);
        assert!(
            self.low.is_empty(),
            "{} counts are lower than Polars', such as:\n{}",
            self.low.len(),
            self.low
                .iter()
                .take(40)
                .cloned()
                .collect::<Vec<_>>()
                .join("\n")
        );
    }
}

/// The units of a `Datetime`, finest first.
const UNITS: [&str; 3] = ["ns", "us", "ms"];

/// Bounds of `datetime_ranges` without a time zone whose datetimes are a few microseconds
/// apart, as their dtypes hold them: each lies from 2 us before the epoch to 2 us after it.
fn bounds_nanoseconds_apart(columns: &mut Columns) -> Vec<Form> {
    let mut bounds = Vec::new();
    for datetime in [-1_001, -1, 999, 1_999] {
        bounds.push(stamp(datetime, "ns", "None"));
        bounds.push(stamp(datetime, "us", "None"));
    }
    // Before the epoch, a `Datetime` in ms would be a millisecond before it.
    for datetime in [999, 1_999] {
        bounds.push(stamp(datetime, "ms", "None"));
        bounds.push(made_datetime(EPOCH, datetime, Some("ms"), None));
    }
    bounds.push(made_datetime(EVE_OF_EPOCH, DAY - 1, None, None));
    bounds.push(made_datetime(EPOCH, 999, Some("us"), None));
    bounds.push(made_datetime(EPOCH, 1_999, None, None));
    let dtype = |unit| datetime_dtype(unit, "None");
    for (datetime, unit) in [(-1, "ns"), (1_999, "ns"), (-1, "us"), (999, "ms")] {
        bounds.push(columns.column(ticks(datetime, unit), &dtype(unit)));
    }
    let date = json!({ "integer": 0 });
    for (held, other) in [
        ((-1, "ns"), (0, "ms")),
        ((1_999, "ns"), (0, "ms")),
        ((-1, "us"), (-1, "ns")),
        ((999, "ms"), (1_999, "ns")),
    ] {
        bounds.push(columns.namesake(
            (ticks(held.0, held.1), &dtype(held.1)),
            (ticks(other.0, other.1), &dtype(other.1)),
        ));
    }
    bounds.push(columns.namesake(
        (date.clone(), "Date"),
        (json!({ "integer": 0 }), &dtype("ms")),
    ));
    bounds.push(columns.column(date.clone(), "Date"));
    bounds.push(literal(date, "Date"));
    bounds.push(made_date(EPOCH));
    bounds
}

/// Bounds of `datetime_ranges` without a time zone whose datetimes are a few milliseconds
/// apart: each lies from 2 ms before the epoch to 2 ms after it.
fn bounds_microseconds_apart(columns: &mut Columns) -> Vec<Form> {
    let mut bounds = Vec::new();
    for datetime in [-1_000_001, -999, 999_999, 1_999_999] {
        for unit in UNITS {
            bounds.push(stamp(datetime, unit, "None"));
        }
    }
    for unit in [Some("ms"), Some("us"), None] {
        bounds.push(made_datetime(EVE_OF_EPOCH, DAY - 999_001, unit, None));
        bounds.push(made_datetime(EPOCH, 999_999, unit, None));
    }
    let dtype = |unit| datetime_dtype(unit, "None");
    for datetime in [-999, 1_999_999] {
        for unit in UNITS {
            bounds.push(columns.column(ticks(datetime, unit), &dtype(unit)));
        }
    }
    for (held, other) in [
        ((999_999, "ns"), (0, "ms")),
        ((0, "ns"), (0, "ms")),
        ((0, "ms"), (0, "ns")),
        ((2_000_000, "ms"), (0, "ns")),
        ((999_999, "us"), (999_999, "ms")),
    ] {
        bounds.push(columns.namesake(
            (ticks(held.0, held.1), &dtype(held.1)),
            (ticks(other.0, other.1), &dtype(other.1)),
        ));
    }
    bounds.push(columns.namesake(
        (json!({ "integer": 0 }), "Date"),
        (json!({ "integer": 0 }), &dtype("ms")),
    ));
    bounds
}

/// Bounds of `datetime_ranges` on the day `date` and the day `before` it, with and without a
/// time zone: none is more than two days from another.
fn bounds_in_zones(
    columns: &mut Columns,
    before: (i64, i64, i64),
    date: (i64, i64, i64),
) -> Vec<Form> {
    let day = |date| json!({ "integer": i64::try_from(at(date, 0) / DAY).expect("a day") });
    let naive = datetime_dtype("us", "None");
    let in_new_york = datetime_dtype("us", "'America/New_York'");
    vec![
        stamp(at(date, 0), "us", "None"),
        stamp(at(date, 9 * HOUR), "ns", "None"),
        stamp(at(date, 4 * HOUR), "us", "'America/New_York'"),
        stamp(at(before, 15 * HOUR + 30 * MINUTE), "ms", "'Asia/Tokyo'"),
        stamp(at(date, 9 * HOUR), "us", "'UTC'"),
        columns.column(ticks(at(date, 9 * HOUR), "us"), &naive),
        columns.column(ticks(at(date, 4 * HOUR), "us"), &in_new_york),
        columns.column(day(date), "Date"),
        literal(day(date), "Date"),
        literal(day(before), "Date"),
        made_date(date),
        made_datetime(date, 9 * HOUR, None, None),
        made_datetime(before, 23 * HOUR, None, Some("America/New_York")),
        made_datetime(date, 30 * MINUTE, Some("ms"), Some("Asia/Tokyo")),
    ]
}

#[test]
fn a_datetime_range_counts_no_fewer_values_than_polars_makes() {
    let mut asked = Asked::default();
    let entry = "polars.datetime_ranges";
    let time_unit = || axis("time_unit", words(&UNITS, doc::choice));

    // Without a time zone, the datetimes are at most 4 us apart, so a range in ns makes at most
    // 4,001 values. A range holds distinct ticks of its time unit, and a truncation to us or ms
    // moves a bound by less than one tick: at most 6 values in those units.
    let mut columns = Columns::new();
    let bounds = bounds_nanoseconds_apart(&mut columns);
    asked.cross(
        entry,
        &columns,
        &[
            axis("start", bounds.clone()),
            axis("end", bounds),
            axis(
                "interval",
                intervals(&["1ns", "999ns", "1us999ns", "1ms999us"]),
            ),
            time_unit(),
            closed(),
        ],
    );

    // The datetimes are at most 4 ms apart, and a truncation to ms moves a bound by less than 1 ms,
    // so a span is at most 5 ms. No interval is shorter than 1 us: at most 5,001 values.
    let mut columns = Columns::new();
    let bounds = bounds_microseconds_apart(&mut columns);
    asked.cross(
        entry,
        &columns,
        &[
            axis("start", bounds.clone()),
            axis("end", bounds),
            axis(
                "interval",
                intervals(&["1us", "1us999ns", "1ms999us", "2ms"]),
            ),
            time_unit(),
            closed(),
        ],
    );

    // The datetimes are at most 2 days apart, and a time zone moves each by less than a day, so a
    // span is under 4 days. No interval is shorter than 1 minute: at most 5,761 values.
    for (before, date) in [(EVE_OF_EPOCH, EPOCH), ((2024, 11, 2), (2024, 11, 3))] {
        let mut columns = Columns::new();
        let bounds = bounds_in_zones(&mut columns, before, date);
        let zones = [
            "UTC",
            "America/New_York",
            "Asia/Tokyo",
            "Pacific/Kiritimati",
        ];
        asked.cross(
            entry,
            &columns,
            &[
                axis("start", bounds.clone()),
                axis("end", bounds),
                axis("interval", intervals(&["1m", "1d", "1w"])),
                axis("time_unit", words(&["ms"], doc::choice)),
                axis(
                    "time_zone",
                    words(&zones, |zone| json!({ "time_zone": zone })),
                ),
                closed(),
            ],
        );
    }

    // Bounds followed by a subset keep the values of their bases, which are 4 ms apart: at most
    // 4,001 values by 1 us.
    let mut columns = Columns::new();
    let unit = datetime_dtype("us", "None");
    let start = subsets(&mut columns, ticks(0, "us"), &unit);
    let end = subsets(&mut columns, ticks(4 * MILLISECOND, "us"), &unit);
    asked.cross(
        entry,
        &columns,
        &[
            axis("start", start),
            axis("end", end),
            axis("interval", intervals(&["1us"])),
        ],
    );

    // Constructors whose datetimes are less than 5 ms apart, one with a float part: at most 5,001
    // values by 1 us. Then those 2 h apart by 1 minute: at most 121 values.
    let midnight = || made_datetime(EPOCH, 0, None, None);
    let columns = Columns::new();
    let close = vec![
        midnight(),
        made_datetime(EPOCH, 5 * MICROSECOND, Some("ns"), None),
        with_float_part(midnight(), "microsecond", 4_999.9),
    ];
    let apart = vec![midnight(), with_float_part(midnight(), "hour", 2.9)];
    for (bounds, every) in [(close, "1us"), (apart, "1m")] {
        asked.cross(
            entry,
            &columns,
            &[
                axis("start", bounds.clone()),
                axis("end", bounds),
                axis("interval", intervals(&[every])),
            ],
        );
    }
    asked.holds(entry);
}

#[test]
fn a_date_range_counts_no_fewer_values_than_polars_makes() {
    let mut asked = Asked::default();
    let entry = "polars.date_ranges";
    // The datetimes of each set are at most 4 days apart, a time zone moves each by less than a
    // day, and no interval that Polars takes is shorter than a day: at most 7 values.
    for (before, date) in [(EVE_OF_EPOCH, EPOCH), ((2024, 11, 2), (2024, 11, 3))] {
        let mut columns = Columns::new();
        let mut bounds = bounds_in_zones(&mut columns, before, date);
        for datetime in [at(before, DAY - 1), at(date, 23 * HOUR)] {
            bounds.push(stamp(datetime, "ns", "None"));
            bounds.push(columns.column(ticks(datetime, "ms"), &datetime_dtype("ms", "None")));
        }
        let day = json!({ "integer": i64::try_from(at(date, 2 * DAY) / DAY).expect("a day") });
        bounds.push(literal(day.clone(), "Date"));
        bounds.push(columns.namesake((day.clone(), "Date"), (day, "Date")));
        asked.cross(
            entry,
            &columns,
            &[
                axis("start", bounds.clone()),
                axis("end", bounds),
                axis(
                    "interval",
                    intervals(&["1d", "2d", "1w", "1mo", "1q", "1y", "1h", "1d1h", "0d"]),
                ),
                closed(),
            ],
        );
    }

    // Bounds followed by a subset, and `polars.date` with a float part, are at most 3 days apart:
    // at most 4 values.
    let mut columns = Columns::new();
    let mut start = subsets(&mut columns, json!({ "integer": 0 }), "Date");
    let mut end = subsets(&mut columns, json!({ "integer": 3 }), "Date");
    start.push(made_date(EPOCH));
    end.push(with_float_part(made_date(EPOCH), "day", 2.9));
    asked.cross(
        entry,
        &columns,
        &[
            axis("start", start),
            axis("end", end),
            axis("interval", intervals(&["1d"])),
        ],
    );
    asked.holds(entry);
}

/// Forms of the time `nanos` after midnight that a bound of `time_ranges` can have without a time
/// zone, such as a `Datetime` of this century and one before the epoch.
fn times_of_day(columns: &mut Columns, nanos: i128) -> Vec<Form> {
    let number = i64::try_from(nanos).expect("a time of the day");
    let integer = json!({ "integer": number });
    let mut forms = vec![
        literal(integer.clone(), "Time"),
        columns.column(integer.clone(), "Time"),
        made_time(number / 1_000),
        plain(number),
        columns.column(integer, "Int64"),
    ];
    for date in [NEW_YEAR, EVE_OF_EPOCH] {
        for unit in UNITS {
            forms.push(stamp(at(date, nanos), unit, "None"));
        }
        forms.push(made_datetime(date, nanos, Some("ms"), None));
        forms.push(made_datetime(date, nanos, None, None));
    }
    forms.push(columns.column(
        ticks(at(NEW_YEAR, nanos), "ms"),
        &datetime_dtype("ms", "None"),
    ));
    forms
}

#[test]
fn a_time_range_counts_no_fewer_values_than_polars_makes() {
    let mut asked = Asked::default();
    let entry = "polars.time_ranges";
    let mut cross = |columns: &Columns, bounds: Vec<Form>, every: &[&str]| {
        asked.cross(
            entry,
            columns,
            &[
                axis("start", bounds.clone()),
                axis("end", bounds),
                axis("interval", intervals(every)),
                closed(),
            ],
        );
    };

    // The times are at most 5 us after midnight, and a truncation moves a `Datetime` of them no
    // further than to that midnight: at most 5,001 values by 1 ns. An interval that is not given
    // is 1 h.
    let mut columns = Columns::new();
    let mut bounds = Vec::new();
    for nanos in [0, 999, 5_000] {
        bounds.extend(times_of_day(&mut columns, nanos));
    }
    for boolean in [false, true] {
        bounds.push(untyped(json!({ "boolean": boolean })));
        bounds.push(columns.column(json!({ "boolean": boolean }), "Boolean"));
    }
    bounds.push(untyped(json!({ "float": 999.5 })));
    cross(&columns, bounds, &["1ns", "999ns"]);

    // The times are within 2 ms of noon, and a truncation to ms moves one by less than 1 ms, so a
    // span is at most 5 ms: at most 5,001 values by 1 us.
    let mut columns = Columns::new();
    let mut bounds = Vec::new();
    for nanos in [-1_000_001, 999_999, 1_999_999] {
        bounds.extend(times_of_day(&mut columns, 12 * HOUR + nanos));
    }
    let noon = i64::try_from(12 * HOUR).expect("noon");
    bounds.push(columns.namesake(
        (json!({ "integer": noon + 999_999 }), "Time"),
        (json!({ "integer": noon }), "Time"),
    ));
    cross(&columns, bounds, &["1us", "1ms999us"]);

    // Integers and floats on each side of an end of the day, at most 9,000 ns apart: at most 9,001
    // values, whether or not Polars takes those past the day. A `Float32` holds the integers about
    // midnight exactly, and none about the end of the day.
    for edge in [
        [-4_000, -1, 0, 4_000],
        [DAY - 5_000, DAY - 1, DAY, DAY + 4_000],
    ] {
        let mut columns = Columns::new();
        let mut bounds = Vec::new();
        for nanos in edge {
            let number = i64::try_from(nanos).expect("about one day");
            #[expect(clippy::cast_precision_loss, reason = "a float holds these integers")]
            let float = json!({ "float": number as f64 });
            bounds.push(plain(number));
            bounds.push(untyped(float.clone()));
            if nanos.abs() <= 4_000 {
                bounds.push(literal(float.clone(), "Float32"));
            }
            bounds.push(columns.column(json!({ "integer": number }), "Int64"));
            bounds.push(columns.column(float, "Float64"));
        }
        cross(&columns, bounds, &["1ns"]);
    }

    // Every bound here that Polars takes is a number or a time within one day of nanoseconds, or a
    // `Datetime`, which Polars reads as its time of the day: at most 1,441 values by 1 minute.
    let mut columns = Columns::new();
    let mut bounds = vec![absent()];
    for nanos in [0, 12 * HOUR, DAY - 1] {
        bounds.extend(times_of_day(&mut columns, nanos));
    }
    for zone in ["'Asia/Tokyo'", "'America/New_York'"] {
        let datetime = at(NEW_YEAR, 9 * HOUR);
        bounds.push(stamp(datetime, "us", zone));
        bounds.push(columns.column(ticks(datetime, "us"), &datetime_dtype("us", zone)));
    }
    for zone in ["Asia/Tokyo", "America/New_York"] {
        bounds.push(made_datetime(NEW_YEAR, 9 * HOUR, Some("ms"), Some(zone)));
        bounds.push(made_datetime(EVE_OF_EPOCH, 23 * HOUR, None, Some(zone)));
    }
    let one = json!({ "integer": 1 });
    for dtype in ["Date", "Duration(time_unit='us')"] {
        bounds.push(literal(one.clone(), dtype));
    }
    bounds.push(columns.column(json!({ "string": "1" }), DECIMAL));
    bounds.push(untyped(json!({ "string": "12:00:00" })));
    bounds.push(form("len".to_owned(), call("polars.len", json!({}))));
    bounds.push(made_date(NEW_YEAR));
    cross(&columns, bounds, &["1m", "150m"]);

    // Bounds followed by a subset keep the times of their bases, which are 4 ms apart: at most
    // 4,001 values by 1 us.
    let mut columns = Columns::new();
    let time = |nanos: i128| json!({ "integer": i64::try_from(nanos).expect("a time") });
    let start = subsets(&mut columns, time(12 * HOUR), "Time");
    let end = subsets(&mut columns, time(12 * HOUR + 4 * MILLISECOND), "Time");
    asked.cross(
        entry,
        &columns,
        &[
            axis("start", start),
            axis("end", end),
            axis("interval", intervals(&["1us"])),
        ],
    );

    // `polars.time` with a float part: times 2 h apart by 1 minute, and 4 us apart by 1 us.
    let columns = Columns::new();
    for (end, every) in [
        (with_float_part(made_time(0), "hour", 2.9), "1m"),
        (with_float_part(made_time(0), "microsecond", 4.9), "1us"),
    ] {
        asked.cross(
            entry,
            &columns,
            &[
                axis("start", vec![made_time(0)]),
                axis("end", vec![end]),
                axis("interval", intervals(&[every])),
            ],
        );
    }
    asked.holds(entry);
}

#[test]
fn an_integer_range_counts_no_fewer_values_than_polars_makes() {
    let mut asked = Asked::default();
    let entry = "polars.int_ranges";
    let text = |text: &str| json!({ "string": text });
    let integer = |number: i64| json!({ "integer": number });
    let float = |number: f64| json!({ "float": number });

    // Every bound is from -4,000 to 4,000: at most 8,000 values by a step of 1.
    let mut columns = Columns::new();
    let mut bounds = vec![
        absent(),
        plain(-4_000),
        plain(-1),
        plain(0),
        plain(3),
        plain(4_000),
        untyped(float(-2.5)),
        untyped(float(2.5)),
        literal(integer(3), "Int8"),
        literal(integer(4_000), "UInt64"),
        literal(integer(-4_000), "Int128"),
        literal(float(2.5), "Float32"),
        literal(text("3"), "Int64"),
        literal(integer(3), "Date"),
        untyped(text("3")),
        untyped(json!({ "boolean": true })),
        untyped(json!({ "boolean": null })),
        form("len".to_owned(), call("polars.len", json!({}))),
    ];
    bounds.push(columns.column(integer(-4_000), "Int64"));
    bounds.push(columns.column(float(2.5), "Float64"));
    bounds.push(columns.column(text("-2.5"), DECIMAL));
    bounds.push(columns.column(text("2.5"), DECIMAL));
    bounds.push(columns.namesake((integer(3), "Int32"), (integer(-4_000), "Int64")));
    let mut steps = vec![
        absent(),
        plain(1),
        plain(-1),
        plain(2),
        plain(-3),
        plain(0),
        untyped(float(1.5)),
        untyped(float(-1.5)),
        literal(text("2"), "Int64"),
    ];
    steps.push(columns.column(integer(-2), "Int64"));
    steps.push(columns.column(text("2.5"), DECIMAL));
    steps.push(columns.namesake((integer(-1), "Int64"), (integer(3), "Int64")));
    steps.push(columns.namesake((integer(7), "Int64"), (integer(2), "Int64")));
    let dtypes = words(&["Int16"], doc::dtype);
    asked.cross(
        entry,
        &columns,
        &[
            axis("start", bounds.clone()),
            axis("end", bounds),
            axis("step", steps),
            axis("dtype", dtypes),
        ],
    );

    // Bounds followed by a subset keep the integers of their bases: at most 4,000 values.
    let mut columns = Columns::new();
    let start = subsets(&mut columns, integer(0), "Int64");
    let end = subsets(&mut columns, integer(4_000), "Int64");
    asked.cross(entry, &columns, &[axis("start", start), axis("end", end)]);

    // Three integers at each end of `Int64`: each set is at most 3 apart.
    for end in [
        [i64::MIN, i64::MIN + 1, i64::MIN + 3],
        [i64::MAX - 3, i64::MAX - 1, i64::MAX],
    ] {
        let columns = Columns::new();
        let bounds: Vec<Form> = end.into_iter().map(plain).collect();
        asked.cross(
            entry,
            &columns,
            &[
                axis("start", bounds.clone()),
                axis("end", bounds),
                axis("step", vec![absent(), plain(-1), plain(2)]),
            ],
        );
    }
    asked.holds(entry);
}

#[test]
fn a_linear_space_counts_no_fewer_samples_than_polars_makes() {
    let mut asked = Asked::default();
    let entry = "polars.linear_spaces";
    let text = |text: &str| json!({ "string": text });
    let integer = |number: i64| json!({ "integer": number });
    let float = |number: f64| json!({ "float": number });

    // A number of samples is here at most 5,000 as each form is read: an integer, a float, a
    // string of one, or the physical value of a temporal literal or column, and at most 5,000 ns of
    // `polars.time` or of a `polars.datetime` in ns. The one `polars.datetime` with a time zone is
    // 19:00:00.005 of 1969-12-31 in New York, 5 h behind UTC then: 00:00:00.005 of 1970-01-01 in
    // UTC, so 5 samples in ms.
    let mut columns = Columns::new();
    let mut counts = vec![
        plain(-1),
        plain(0),
        plain(1),
        plain(5),
        plain(4_000),
        untyped(float(5.7)),
        untyped(float(0.5)),
        untyped(float(-0.5)),
        untyped(text("5")),
        untyped(text("+5")),
        untyped(text(" 5")),
        untyped(json!({ "boolean": true })),
        untyped(json!({ "boolean": null })),
        literal(integer(5), "Int32"),
        literal(integer(5), "UInt64"),
        literal(float(5.7), "Float32"),
        literal(integer(5), "Date"),
        literal(integer(5), "Time"),
        literal(integer(5), "Duration(time_unit='ms')"),
        literal(integer(5), &datetime_dtype("ns", "None")),
        literal(integer(5), &datetime_dtype("ms", "None")),
        literal(integer(-5), &datetime_dtype("ms", "None")),
        literal(integer(5), &datetime_dtype("us", "'Asia/Tokyo'")),
        made_date((1970, 1, 6)),
        made_date(EVE_OF_EPOCH),
        made_datetime(EPOCH, 5 * MICROSECOND, None, None),
        made_datetime(EPOCH, 5 * MICROSECOND, Some("ns"), None),
        made_datetime(EPOCH, 5 * MILLISECOND, Some("ms"), None),
        made_datetime(EVE_OF_EPOCH, DAY - 1, None, None),
        made_datetime(
            EVE_OF_EPOCH,
            19 * HOUR + 5 * MILLISECOND,
            Some("ms"),
            Some("America/New_York"),
        ),
        made_time(5),
        form("len".to_owned(), call("polars.len", json!({}))),
        Form {
            name: "5 cast to Int32".to_owned(),
            argument: Some(doc::then(
                integer_literal(5),
                [call("Expr.cast", json!({ "dtype": doc::dtype("Int32") }))],
            )),
        },
    ];
    counts.push(columns.column(integer(5), "Int64"));
    counts.push(columns.column(text("5"), "String"));
    counts.push(columns.column(float(5.7), "Float64"));
    counts.push(columns.column(text("5.7"), DECIMAL));
    counts.push(columns.column(integer(5), &datetime_dtype("ms", "None")));
    counts.push(columns.column(integer(5), &datetime_dtype("us", "'America/New_York'")));
    counts.push(columns.column(integer(5), "Duration(time_unit='ns')"));
    counts.push(columns.namesake((integer(5), "Int64"), (integer(3), "Int64")));
    counts.push(columns.namesake(
        (integer(5), &datetime_dtype("ms", "None")),
        (integer(3), &datetime_dtype("ns", "None")),
    ));
    let ends = || vec![plain(0), untyped(float(1.5)), literal(integer(1), "Date")];
    asked.cross(
        entry,
        &columns,
        &[
            axis("start", ends()),
            axis("end", ends()),
            axis("num_samples", counts),
            closed(),
            axis(
                "as_array",
                vec![
                    absent(),
                    Form {
                        name: "true".to_owned(),
                        argument: Some(doc::boolean(true)),
                    },
                ],
            ),
        ],
    );

    // A `num_samples` followed by a subset keeps the value of its base, and each float part is
    // truncated: at most 4,999 samples.
    let mut columns = Columns::new();
    let mut counts = followed_by_a_subset(&plain(5));
    counts.extend(subsets(&mut columns, integer(4_000), "Int64"));
    counts.extend([
        with_float_part(made_date((1970, 1, 1)), "day", 6.9),
        with_float_part(made_datetime(EPOCH, 0, None, None), "microsecond", 4_999.9),
        with_float_part(made_time(0), "microsecond", 4.9),
    ]);
    asked.cross(
        entry,
        &columns,
        &[
            axis("start", vec![plain(0)]),
            axis("end", vec![plain(1)]),
            axis("num_samples", counts),
        ],
    );
    asked.holds(entry);
}
