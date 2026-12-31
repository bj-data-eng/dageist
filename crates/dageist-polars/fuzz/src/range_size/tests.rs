//! What the guard holds and what it lets through. No test here asks Polars for a range.

use polars::prelude::{
    DataFrame, DataType, IntoColumn, IntoLazy, IntoSeries, NamedFrom, Series, TimeUnit, col, df,
};
use serde_json::{Value, json};

use super::*;
use crate::doc::{
    self, call, column, column_call, column_then, columns as columns_of, document, element,
    evaluating, expression_from, integer_literal, many, rolled, split, step, string_literal, then,
    window_grouping,
};

/// Three rows: `a` of the integers 1, 2 and 3.
fn three() -> DataFrame {
    df!("a" => [1_i64, 2, 3], "s" => ["x", "y", "z"]).expect("a table")
}

/// The expression argument of the call of `entry` given `arguments`.
fn range(entry: &str, arguments: Value) -> Value {
    expression_from(call(entry, arguments), Vec::new())
}

/// The document of a `select` of `items`.
fn selecting(items: Vec<Value>) -> String {
    document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(items) }),
    )])
}

fn held_on(table: &DataFrame, entry: &str, arguments: Value) -> bool {
    past_what_is_asked(&selecting(vec![range(entry, arguments)]), &[table], &[])
}

fn held(entry: &str, arguments: Value) -> bool {
    held_on(&three(), entry, arguments)
}

fn literal(value: Value, dtype: &str) -> Value {
    expression_from(
        call(
            "polars.lit",
            json!({ "value": value, "dtype": doc::dtype(dtype) }),
        ),
        Vec::new(),
    )
}

fn made(entry: &str, parts: &[(&str, i64)]) -> Value {
    let arguments: serde_json::Map<String, Value> = parts
        .iter()
        .map(|(name, number)| ((*name).to_owned(), integer_literal(*number)))
        .collect();
    range(entry, Value::Object(arguments))
}

fn date(year: i64, month: i64, day: i64) -> Value {
    made(
        "polars.date",
        &[("year", year), ("month", month), ("day", day)],
    )
}

fn datetime(year: i64, month: i64, day: i64, hour: i64) -> Value {
    made(
        "polars.datetime",
        &[
            ("year", year),
            ("month", month),
            ("day", day),
            ("hour", hour),
        ],
    )
}

fn interval(text: &str) -> Value {
    json!({ "duration": text })
}

fn ints(start: i64, end: i64) -> Value {
    json!({ "start": integer_literal(start), "end": integer_literal(end) })
}

#[test]
fn int_ranges_are_held_by_the_distance_over_the_step() {
    let entry = "polars.int_ranges";
    assert!(held(entry, ints(0, 4_294_967_296)));
    assert!(held(entry, ints(i64::MIN, i64::MAX)));
    assert!(held(
        entry,
        json!({ "start": integer_literal(4_294_967_296_i64) })
    ));
    assert!(!held(entry, ints(0, 1_000)));
    assert!(!held(entry, ints(4_294_967_296, 0)));
    assert!(!held(entry, ints(i64::MAX - 3, i64::MAX)));
    // A step shortens the range, and a step the guard cannot read is taken as 1.
    let stepped = |step: Value| {
        let mut arguments = ints(0, 1_000_000_000);
        arguments["step"] = step;
        held(entry, arguments)
    };
    assert!(!stepped(integer_literal(1_000_000)));
    assert!(stepped(integer_literal(1)));
    assert!(stepped(then(column("a"), [call("Expr.sum", json!({}))])));
    // A negative step counts down.
    let down = json!({
        "start": integer_literal(1_000_000_000),
        "end": integer_literal(0),
        "step": integer_literal(-1),
    });
    assert!(held(entry, down));
    // A bound of a column is read from the tables, the greatest and the least of it.
    let wide = df!("a" => [0_i64, 4_294_967_296]).expect("a table");
    let to_column = json!({ "start": integer_literal(0), "end": column("a") });
    assert!(held_on(&wide, entry, to_column.clone()));
    assert!(!held_on(&three(), entry, to_column));
    let first = json!({
        "start": integer_literal(0),
        "end": then(column("a"), [call("Expr.first", json!({}))]),
    });
    assert!(held_on(&wide, entry, first));
}

#[test]
fn the_key_of_a_join_is_counted_on_both_tables() {
    // A join evaluates its key on each of its two tables of three rows: 16,666 values a row make
    // 99,996 on the two, and one more a row makes 100,002.
    for entry in ["LazyFrame.join", "LazyFrame.join_asof"] {
        let joining = |end: i64| {
            let key = range("polars.int_ranges", ints(0, end));
            document(vec![step(
                "s",
                entry,
                json!({ "other": { "table": "other" }, "on": { "list": [key] } }),
            )])
        };
        let tables = [&three(), &three()];
        assert!(
            !past_what_is_asked(&joining(16_666), &tables, &[]),
            "{entry}"
        );
        assert!(
            past_what_is_asked(&joining(16_667), &tables, &[]),
            "{entry}"
        );
    }
}

#[test]
fn a_key_of_left_on_and_right_on_is_counted_once_for_each_side() {
    // Each side is a call of its own, evaluated on one of the two tables of three rows: 16,666
    // values a row on each side make 99,996, and one more a row makes 100,002.
    for entry in ["LazyFrame.join", "LazyFrame.join_asof"] {
        let joining = |end: i64| {
            let key = range("polars.int_ranges", ints(0, end));
            document(vec![step(
                "s",
                entry,
                json!({
                    "other": { "table": "other" },
                    "left_on": { "list": [key.clone()] },
                    "right_on": { "list": [key] },
                }),
            )])
        };
        let tables = [&three(), &three()];
        assert!(
            !past_what_is_asked(&joining(16_666), &tables, &[]),
            "{entry}"
        );
        assert!(
            past_what_is_asked(&joining(16_667), &tables, &[]),
            "{entry}"
        );
    }
}

#[test]
fn a_temporal_range_is_held_by_its_span_over_its_interval() {
    let dates = |first: Value, last: Value| json!({ "start": first, "end": last });
    assert!(held(
        "polars.date_ranges",
        dates(date(1, 1, 1), date(9999, 1, 1))
    ));
    assert!(!held(
        "polars.date_ranges",
        dates(date(2024, 1, 1), date(2024, 2, 1))
    ));
    assert!(!held(
        "polars.date_ranges",
        dates(date(9999, 1, 1), date(1, 1, 1))
    ));
    let datetime_bounds = |text: &str| {
        json!({
            "start": datetime(2024, 1, 1, 0),
            "end": datetime(2024, 1, 2, 0),
            "interval": interval(text),
        })
    };
    let entry = "polars.datetime_ranges";
    // A day of nanoseconds, and of the spellings that Python normalizes to them.
    for fine in ["1ns", "1NS", "1 n s", "1500ns", "1us", "+1ms"] {
        assert!(held(entry, datetime_bounds(fine)), "{fine}");
    }
    for coarse in ["1h", "1 H", "1d", "1mo", "1q", "1y", "1w"] {
        assert!(!held(entry, datetime_bounds(coarse)), "{coarse}");
    }
    // What is no duration, or is not positive, makes no value.
    for refused in ["", "0ns", "-1ns", "1x", "ns", "1"] {
        assert!(!held(entry, datetime_bounds(refused)), "{refused}");
    }
    // A `date_ranges` takes whole days alone, and Polars refuses another interval.
    let dates_by = |text: &str| {
        held(
            "polars.date_ranges",
            json!({ "start": date(1, 1, 1), "end": date(9999, 1, 1), "interval": interval(text) }),
        )
    };
    assert!(!dates_by("1us"));
    assert!(!dates_by("1d1h"));
    assert!(dates_by("1d"));
    // An amount past what is added up cannot be read.
    assert!(held(entry, datetime_bounds("18446744073709551617ns")));
    // A time zone moves a local time by less than a day.
    let zoned = json!({
        "start": datetime(2024, 1, 1, 0),
        "end": datetime(2024, 1, 1, 0),
        "interval": interval("1ns"),
        "time_zone": { "time_zone": "Europe/London" },
    });
    assert!(held(entry, zoned));
    // A column is the values that the tables hold, in its own unit.
    let column_bounds = |unit: TimeUnit| {
        let table = DataFrame::new(
            2,
            vec![
                Series::new("a".into(), [1_i64, 3])
                    .cast(&DataType::Datetime(unit, None))
                    .expect("a datetime column")
                    .into_column(),
            ],
        )
        .expect("a table");
        held_on(
            &table,
            entry,
            json!({ "start": column("a"), "end": column("a"), "interval": interval("1ns") }),
        )
    };
    assert!(!column_bounds(TimeUnit::Nanoseconds));
    assert!(column_bounds(TimeUnit::Milliseconds));
    // A bound that cannot be read holds the case.
    let summed = then(column("a"), [call("Expr.sum", json!({}))]);
    assert!(held(entry, dates(summed, date(2024, 1, 1))));
}

/// A `Datetime` in time unit `us` of `microseconds` since the Unix epoch, in `zone` as Python
/// writes it.
fn timestamp(microseconds: i64, zone: &str) -> Value {
    literal(
        json!({ "integer": microseconds }),
        &format!("Datetime(time_unit='us', time_zone={zone})"),
    )
}

/// 2024-01-01, 19,723 days after the Unix epoch.
fn new_year() -> Value {
    literal(json!({ "integer": 19_723 }), "Date")
}

/// Three rows of 2024-01-01 in the column `d`.
fn new_years() -> DataFrame {
    DataFrame::new(
        3,
        vec![
            Series::new("d".into(), [19_723_i32; 3])
                .cast(&DataType::Date)
                .expect("a date column")
                .into_column(),
        ],
    )
    .expect("a table")
}

/// Whether the `datetime_ranges` of `start` and `end` by `every`, given `time_zone` where it is
/// some, is held on [`new_years`].
fn held_between(start: &Value, end: &Value, every: &str, time_zone: Option<&str>) -> bool {
    let mut arguments = json!({ "start": start, "end": end, "interval": interval(every) });
    if let Some(zone) = time_zone {
        arguments["time_zone"] = json!({ "time_zone": zone });
    }
    held_on(&new_years(), "polars.datetime_ranges", arguments)
}

#[test]
fn a_date_beside_a_bound_in_a_time_zone_is_midnight_in_that_zone() {
    // 04:00 UTC of 2024-01-01 is 23:00 of the day before in New York, an hour before the `Date`
    // begins there, though four hours after it begins in UTC.
    let in_new_york = timestamp(1_704_081_600_000_000, "'America/New_York'");
    // 15:30 UTC of 2023-12-31 is half an hour after the `Date` begins in Tokyo.
    let in_tokyo = timestamp(1_704_036_600_000_000, "'Asia/Tokyo'");
    for (form, date) in [("a literal", new_year()), ("a column", column("d"))] {
        assert!(held_between(&in_new_york, &date, "1ns", None), "{form}");
        assert!(held_between(&date, &in_tokyo, "1ns", None), "{form}");
    }
}

#[test]
fn a_date_beside_a_bound_is_midnight_in_the_time_zone_given() {
    let four_hours = timestamp(1_704_081_600_000_000, "'UTC'");
    let half_past_three = timestamp(1_704_036_600_000_000, "'UTC'");
    for (form, date) in [("a literal", new_year()), ("a column", column("d"))] {
        let zone = Some("America/New_York");
        assert!(held_between(&four_hours, &date, "1ns", zone), "{form}");
        let zone = Some("Asia/Tokyo");
        assert!(held_between(&date, &half_past_three, "1ns", zone), "{form}");
    }
}

#[test]
fn naive_bounds_in_a_time_zone_given_are_counted_across_its_transitions() {
    // 2024-11-03 00:00 and 09:00. New York's clocks go back that night, so ten hours pass between
    // them: three rows of the seconds of nine hours are 97,203 values, and of ten are 108,003.
    let midnight = timestamp(1_730_592_000_000_000, "None");
    let nine = timestamp(1_730_624_400_000_000, "None");
    let zone = Some("America/New_York");
    assert!(held_between(&midnight, &nine, "1s", zone));
    assert!(!held_between(&midnight, &nine, "1s", None));
    // The guard reads no transition: a bound that the zone moves widens the span by a day.
    for (form, bound) in [("a literal", midnight), ("a `Date` column", column("d"))] {
        assert!(held_between(&bound, &bound, "1ns", zone), "{form}");
        assert!(!held_between(&bound, &bound, "1ns", None), "{form}");
    }
}

/// A table of one column `a` of `height` rows.
fn rows(height: usize) -> DataFrame {
    df!("a" => vec![0_i64; height]).expect("a table")
}

/// A `Datetime` of `ticks` of `unit` since the Unix epoch, without a time zone.
fn datetime_literal(ticks: i64, unit: &str) -> Value {
    literal(
        json!({ "integer": ticks }),
        &format!("Datetime(time_unit='{unit}', time_zone=None)"),
    )
}

#[test]
fn a_date_range_of_datetime_bounds_is_counted_between_their_days() {
    // Polars casts both bounds to `Date`: from 2024-01-01 23:00 to 2024-01-02 00:00 are two days,
    // though an hour apart, so 60,000 rows make 120,000 values.
    let arguments = json!({
        "start": datetime_literal(1_704_150_000_000_000, "us"),
        "end": datetime_literal(1_704_153_600_000_000, "us"),
    });
    assert!(held_on(
        &rows(60_000),
        "polars.date_ranges",
        arguments.clone()
    ));
    assert!(!held_on(&rows(40_000), "polars.date_ranges", arguments));
}

#[test]
fn an_interval_is_truncated_to_the_time_unit_of_the_range() {
    // Bounds 20 ms apart by `1ms999us` in milliseconds are 21 values, by steps of 1 ms: 8,000
    // rows make 168,000.
    let table = rows(8_000);
    let held = |start: Value, end: Value, every: &str, time_unit: Option<&str>| {
        let mut arguments = json!({ "start": start, "end": end, "interval": interval(every) });
        if let Some(unit) = time_unit {
            arguments["time_unit"] = doc::choice(unit);
        }
        held_on(&table, "polars.datetime_ranges", arguments)
    };
    let millisecond = 1_704_067_200_000_i64;
    let ms = |after: i64| datetime_literal(millisecond + after, "ms");
    let us = |after: i64| datetime_literal(millisecond * 1_000 + after, "us");
    assert!(held(ms(0), ms(20), "1ms999us", None));
    assert!(held(us(0), us(20_000), "1ms999us", Some("ms")));
    // A bound in milliseconds beside one in microseconds gives a range in milliseconds.
    assert!(held(us(0), ms(20), "1ms999us", None));
    assert!(held(ms(0), us(20_000), "1MS 999us", None));
    // So does a `polars.datetime` in milliseconds.
    let constructed = |microsecond: i64| {
        range(
            "polars.datetime",
            json!({
                "year": integer_literal(2024),
                "month": integer_literal(1),
                "day": integer_literal(1),
                "microsecond": integer_literal(microsecond),
                "time_unit": doc::choice("ms"),
            }),
        )
    };
    assert!(held(constructed(0), constructed(20_000), "1ms999us", None));
    // In microseconds, `1us999ns` is 1 us: 21 values over 20 us.
    assert!(held(us(0), us(20), "1us999ns", Some("us")));
    // Where the range counts in microseconds or nanoseconds, the interval is kept: 11 values.
    assert!(!held(us(0), us(20_000), "1ms999us", None));
    assert!(!held(ms(0), ms(20), "1ms999999ns", None));
    assert!(!held(us(0), us(20), "1us999ns", None));
}

#[test]
fn a_bound_is_truncated_to_the_time_unit_of_the_range() {
    // 999 us and 1,000 us after a second are 0 ms and 1 ms in milliseconds, so two values by
    // `1ms`: 60,000 rows make 120,000.
    let second = 1_704_067_200_000_000_i64;
    let arguments = |time_unit: &str| {
        json!({
            "start": datetime_literal(second + 999, "us"),
            "end": datetime_literal(second + 1_000, "us"),
            "interval": interval("1ms"),
            "time_unit": doc::choice(time_unit),
        })
    };
    let table = rows(60_000);
    assert!(held_on(&table, "polars.datetime_ranges", arguments("ms")));
    assert!(!held_on(&table, "polars.datetime_ranges", arguments("us")));
}

#[test]
fn a_datetime_that_polars_datetime_makes_is_truncated_to_its_time_unit() {
    // `polars.datetime` in ms makes 00:00 of a `microsecond` of 999, from which 00:00 and 999 us
    // are 999,001 values by `1ns`.
    let made_in = |time_unit: &str| {
        range(
            "polars.datetime",
            json!({
                "year": integer_literal(2024),
                "month": integer_literal(1),
                "day": integer_literal(1),
                "microsecond": integer_literal(999),
                "time_unit": doc::choice(time_unit),
            }),
        )
    };
    let time = literal(json!({ "integer": 999_000 }), "Time");
    for (entry, end) in [
        ("polars.datetime_ranges", made_in("us")),
        ("polars.time_ranges", time),
    ] {
        let arguments = json!({ "start": made_in("ms"), "end": end, "interval": interval("1ns") });
        assert!(held(entry, arguments), "{entry}");
    }
}

/// A table of the columns `a` and `b`, each `height` rows of one value of its dtype.
fn bounds_table(height: usize, a: (i64, &DataType), b: (i64, &DataType)) -> DataFrame {
    let bound = |name: &str, (value, dtype): (i64, &DataType)| {
        Series::new(name.into(), vec![value; height])
            .cast(dtype)
            .expect("a temporal column")
            .into_column()
    };
    DataFrame::new(height, vec![bound("a", a), bound("b", b)]).expect("a table")
}

#[test]
fn a_column_name_that_tables_hold_in_two_time_units_counts_as_each_of_them() {
    let held = |working: &DataFrame, connected: &DataFrame, every: &str| {
        let arguments =
            json!({ "start": column("a"), "end": column("b"), "interval": interval(every) });
        let selected = selecting(vec![range("polars.datetime_ranges", arguments)]);
        past_what_is_asked(&selected, &[working, connected], &[])
    };
    let [ns, ms] =
        [TimeUnit::Nanoseconds, TimeUnit::Milliseconds].map(|unit| DataType::Datetime(unit, None));
    let in_ms = bounds_table(1, (0, &ms), (0, &ms));
    let in_ns = bounds_table(1, (0, &ns), (0, &ns));
    // From 0 to 999,999 ns by `1us` in nanoseconds are 1,000 values: 200 rows make 200,000,
    // though the connected table holds the names in ms.
    let working = bounds_table(200, (0, &ns), (999_999, &ns));
    assert!(held(&working, &in_ms, "1us"));
    // So do they where the working column of the start is a `Date`, which gives no time unit.
    let working = bounds_table(200, (0, &DataType::Date), (999_999, &ns));
    assert!(held(&working, &in_ms, "1us"));
    // Bounds 20 ms apart in ms by `1ms999us` are 21 values, by steps of 1 ms: 8,000 rows make
    // 168,000, though the connected table holds the names in ns, which truncates no interval.
    let working = bounds_table(8_000, (0, &ms), (20, &ms));
    assert!(held(&working, &in_ns, "1ms999us"));
}

/// Three rows of the three columns `i`, `v` and `w`.
fn three_columns() -> DataFrame {
    df!("i" => [1_i64, 2, 3], "v" => [4_i64, 5, 6], "w" => [7_i64, 8, 9]).expect("a table")
}

#[test]
fn an_argument_that_a_frame_step_runs_on_each_column_is_counted_for_each() {
    // 12,000 values a row are 36,000 on three rows, and 108,000 on three columns of them.
    let many_values = || range("polars.int_ranges", ints(0, 12_000));
    let held = |entry: &str, arguments: Value| {
        past_what_is_asked(
            &document(vec![step("s", entry, arguments)]),
            &[&three_columns()],
            &[],
        )
    };
    assert!(!held(
        "LazyFrame.with_columns",
        json!({ "exprs": many(vec![many_values()]) })
    ));
    for (entry, parameter) in [
        ("LazyFrame.fill_null", "value"),
        ("LazyFrame.shift", "fill_value"),
        ("LazyFrame.shift", "n"),
        ("LazyFrame.quantile", "quantile"),
    ] {
        assert!(
            held(entry, json!({ parameter: many_values() })),
            "{entry} {parameter}"
        );
    }
    // A `pivot` runs its aggregate on each column of values, for each pair of rows: 5,000 values
    // a row are 45,000 for the pairs, and 135,000 for three columns.
    assert!(held(
        "LazyFrame.pivot",
        json!({ "aggregate_function": range("polars.int_ranges", ints(0, 5_000)) })
    ));
}

#[test]
fn a_range_of_time_values_is_bounded_by_the_day() {
    let entry = "polars.time_ranges";
    assert!(held(entry, json!({ "interval": interval("1ns") })));
    assert!(held(entry, json!({ "interval": interval("1us") })));
    assert!(!held(entry, json!({ "interval": interval("1m") })));
    assert!(!held(entry, json!({})));
    let summed = then(column("a"), [call("Expr.sum", json!({}))]);
    assert!(held(
        entry,
        json!({ "start": summed.clone(), "interval": interval("1ns") })
    ));
    assert!(!held(
        entry,
        json!({ "start": summed, "interval": interval("1h") })
    ));
    // The integers of a column are nanoseconds since midnight.
    assert!(!held(
        entry,
        json!({ "start": column("a"), "end": column("a"), "interval": interval("1ns") })
    ));
}

#[test]
fn a_boolean_bound_of_a_range_of_time_values_is_a_nanosecond_after_midnight() {
    let entry = "polars.time_ranges";
    let held_from = |table: &DataFrame, start: Value, text: &str| {
        held_on(
            table,
            entry,
            json!({ "start": start, "interval": interval(text) }),
        )
    };
    let booleans = df!("a" => [true, false]).expect("a table");
    let bounds = [
        ("a column", column("a")),
        (
            "a literal",
            expression_from(
                call("polars.lit", json!({ "value": { "boolean": true } })),
                Vec::new(),
            ),
        ),
        ("an integer", literal(json!({ "integer": 5 }), "Boolean")),
        ("a float", literal(json!({ "float": 1e20 }), "Boolean")),
    ];
    for (form, start) in bounds {
        assert!(held_from(&booleans, start.clone(), "1us"), "{form}");
        assert!(!held_from(&booleans, start, "1h"), "{form}");
    }
}

#[test]
fn a_literal_with_a_numeric_dtype_is_read_as_its_cast() {
    let entry = "polars.int_ranges";
    let to = |start: Value| json!({ "start": start, "end": integer_literal(1_000_000_000) });
    for start in [
        literal(json!({ "boolean": true }), "Int64"),
        literal(json!({ "string": "5" }), "Int64"),
    ] {
        assert!(held(entry, to(start.clone())), "{start}");
    }
    assert!(!held(
        entry,
        json!({ "start": integer_literal(0), "end": literal(json!({ "string": "5" }), "Int64") })
    ));
    for step in [
        literal(json!({ "boolean": true }), "Int64"),
        literal(json!({ "string": "1" }), "Int64"),
    ] {
        let mut arguments = ints(0, 1_000_000_000);
        arguments["step"] = step.clone();
        assert!(held(entry, arguments), "{step}");
    }
}

#[test]
fn a_column_that_no_table_holds_and_a_value_past_int128_cannot_be_read() {
    assert!(held(
        "polars.int_ranges",
        json!({ "start": integer_literal(0), "end": column("missing") })
    ));
    let past = DataFrame::new(
        1,
        vec![
            Series::new("a".into(), [u64::MAX])
                .cast(&DataType::UInt128)
                .and_then(|values| &values * &values)
                .expect("a value past Int128")
                .into_column(),
        ],
    )
    .expect("a table");
    assert!(held_on(
        &past,
        "polars.int_ranges",
        json!({ "start": integer_literal(0), "end": column("a") })
    ));
    // Polars refuses a `Binary` in each way, so it makes no value.
    let binary = df!("a" => [b"1".as_slice()]).expect("a table");
    assert!(!held_on(
        &binary,
        "polars.int_ranges",
        json!({ "start": integer_literal(0), "end": column("a") })
    ));
}

#[test]
fn a_literal_with_a_dtype_is_read_as_the_value_its_cast_gives() {
    // A `Float32` holds 999999984306749440 for 10**18, so about 15.7 billion integers stand between
    // them.
    let entry = "polars.int_ranges";
    let end = integer_literal(1_000_000_000_000_000_000);
    for start in [
        literal(
            json!({ "integer": 1_000_000_000_000_000_000_i64 }),
            "Float32",
        ),
        literal(json!({ "float": 1e18 }), "Float32"),
        literal(json!({ "string": "1000000000000000000" }), "Float32"),
    ] {
        assert!(
            held(entry, json!({ "start": start, "end": end })),
            "{start}"
        );
    }
    // A `Float64` holds 10**18, so no value stands between them.
    assert!(!held(
        entry,
        json!({ "start": literal(json!({ "integer": 1_000_000_000_000_000_000_i64 }), "Float64"), "end": end })
    ));
    // As a time of the day, a `Float32` holds 394,368 nanoseconds less than this.
    let time = 43_200_002_000_000_i64;
    let bounds = |start: Value| {
        json!({
            "start": start,
            "end": literal(json!({ "integer": time }), "Time"),
            "interval": interval("1ns"),
        })
    };
    assert!(held(
        "polars.time_ranges",
        bounds(literal(json!({ "integer": time }), "Float32"))
    ));
    assert!(!held(
        "polars.time_ranges",
        bounds(literal(json!({ "integer": time }), "Int64"))
    ));
    // A temporal dtype counts its integer in its own unit: days, or the ticks of its time unit.
    let from = |dtype: &str| {
        json!({
            "start": literal(json!({ "integer": -700_000 }), dtype),
            "end": date(2024, 1, 1),
            "interval": interval("1d"),
        })
    };
    assert!(held("polars.date_ranges", from("Date")));
    assert!(!held(
        "polars.date_ranges",
        from("Datetime(time_unit='ms', time_zone=None)")
    ));
    // Polars casts no `String` to a `Date`, a `Datetime` or a `Time`, so the cast gives no value.
    assert!(!held(
        "polars.date_ranges",
        json!({ "start": literal(json!({ "string": "0001-01-01" }), "Date"), "end": date(2024, 1, 1) })
    ));
}

#[test]
fn a_null_bound_of_any_dtype_makes_no_value() {
    let entry = "polars.datetime_ranges";
    for dtype in [
        "Date",
        "Time",
        "Int64",
        "Datetime(time_unit='us', time_zone=None)",
    ] {
        let start = literal(json!({ "boolean": null }), dtype);
        assert!(
            !held(
                entry,
                json!({ "start": start, "end": date(2024, 1, 1), "interval": interval("1ns") })
            ),
            "{dtype}"
        );
    }
}

#[test]
fn a_time_in_a_zone_bounds_a_range_of_time_values_by_the_day() {
    let zoned = range(
        "polars.datetime",
        json!({
            "year": integer_literal(2024),
            "month": integer_literal(1),
            "day": integer_literal(1),
            "hour": integer_literal(10),
            "time_zone": { "time_zone": "Asia/Tokyo" },
        }),
    );
    // Three rows of the seconds from 01:00 to 11:00 are 108,003 values: the start is read in UTC.
    let entry = "polars.time_ranges";
    let end = literal(json!({ "integer": 39_600_000_000_000_i64 }), "Time");
    assert!(held(
        entry,
        json!({ "start": zoned, "end": end, "interval": interval("1s") })
    ));
}

#[test]
fn linear_spaces_are_held_by_their_number_of_samples() {
    let entry = "polars.linear_spaces";
    let samples = |num_samples: Value| json!({ "start": integer_literal(0), "end": integer_literal(1), "num_samples": num_samples });
    assert!(held(entry, samples(integer_literal(4_294_967_295))));
    assert!(!held(entry, samples(integer_literal(1_000))));
    assert!(!held(entry, samples(integer_literal(-1))));
    assert!(held(entry, samples(doc::float_literal(1e12))));
    // A call that keeps a subset of a literal's values keeps the bound of the literal.
    let head = |number: i64| {
        then(
            integer_literal(number),
            [call("Expr.head", json!({ "n": integer_literal(1) }))],
        )
    };
    assert!(!held(entry, samples(head(2))));
    assert!(held(entry, samples(head(1_000_000_000))));
    assert!(held(
        entry,
        samples(then(integer_literal(2), [call("Expr.exp", json!({}))]))
    ));
    // A cast of an integer literal to an integer dtype keeps its value.
    let cast = |number: i64, dtype: &str| {
        then(
            integer_literal(number),
            [call("Expr.cast", json!({ "dtype": doc::dtype(dtype) }))],
        )
    };
    assert!(!held(entry, samples(cast(2, "Int32"))));
    assert!(held(entry, samples(cast(1_000_000_000, "UInt64"))));
    assert!(held(
        entry,
        samples(cast(1_000, "Datetime(time_unit='ns', time_zone=None)"))
    ));
    assert!(held(entry, samples(string_literal("1000000000"))));
    // A temporal value is read by Polars as its physical value.
    let stamp = literal(
        json!({ "integer": 1_700_000_000_000_000_i64 }),
        "Datetime(time_unit='us', time_zone=None)",
    );
    assert!(held(entry, samples(stamp)));
    assert!(held(entry, samples(datetime(2024, 1, 1, 0))));
    let stamps = DataFrame::new(
        1,
        vec![
            Series::new("a".into(), [1_700_000_000_000_i64])
                .cast(&DataType::Datetime(TimeUnit::Milliseconds, None))
                .expect("a datetime column")
                .into_column(),
        ],
    )
    .expect("a table");
    assert!(held_on(&stamps, entry, samples(column("a"))));
    // As an array, Polars makes the width for every row before it reads one, and refuses a column.
    let as_array = |num_samples: Value| {
        let mut arguments = samples(num_samples);
        arguments["as_array"] = doc::boolean(true);
        arguments
    };
    assert!(held(entry, as_array(integer_literal(1_000_000_000_000))));
    assert!(!held(entry, as_array(integer_literal(2))));
    assert!(!held_on(&stamps, entry, as_array(column("a"))));
    assert!(held(
        entry,
        samples(then(column("a"), [call("Expr.sum", json!({}))]))
    ));
}

#[test]
fn a_number_of_samples_that_polars_datetime_makes_in_a_time_zone_is_its_value_in_utc() {
    // 23:00 of 1969-12-31 in New York is 04:00 UTC of 1970-01-01, 14,400,000 ms after the Unix
    // epoch, so as many samples, though the local time is before the epoch.
    let before_the_epoch = range(
        "polars.datetime",
        json!({
            "year": integer_literal(1969),
            "month": integer_literal(12),
            "day": integer_literal(31),
            "hour": integer_literal(23),
            "time_unit": doc::choice("ms"),
            "time_zone": { "time_zone": "America/New_York" },
        }),
    );
    assert!(held(
        "polars.linear_spaces",
        json!({ "start": integer_literal(0), "end": integer_literal(1), "num_samples": before_the_epoch })
    ));
}

#[test]
fn the_values_of_every_row_call_window_and_column_are_added_up() {
    let entry = "polars.int_ranges";
    let of = |count: i64| range(entry, ints(0, count));
    let held = |items: Vec<Value>| past_what_is_asked(&selecting(items), &[&three()], &[]);
    // Three rows of 30,000 values are 90,000, and of 40,000 are 120,000.
    assert!(!held(vec![of(30_000)]));
    assert!(held(vec![of(40_000)]));
    assert!(held(vec![of(20_000), of(20_000)]));
    // A window can evaluate the call once for each pair of rows.
    let windowed = then(
        of(20_000),
        [call(
            "Expr.over",
            json!({ "partition_by": many(vec![column("a")]) }),
        )],
    );
    assert!(held(vec![windowed]));
    // A root that reads several columns evaluates the call once for each.
    let several = then(
        expression_from(
            call("polars.col", json!({ "name": { "columns": ["a", "s"] } })),
            Vec::new(),
        ),
        [call("Expr.add", json!({ "other": of(20_000) }))],
    );
    assert!(held(vec![several]));
    // An empty table is one evaluation: a list of literals is a scalar.
    let empty = three().clear();
    assert!(held_on(&empty, entry, ints(0, 200_000)));
    // A range as a bound of a range is one the guard cannot read.
    assert!(held(vec![range(
        entry,
        json!({ "start": integer_literal(0), "end": of(3) })
    )]));
}

#[test]
fn a_document_of_several_steps_and_a_string_that_cannot_be_read_are_held() {
    let small = selecting(vec![range("polars.int_ranges", ints(0, 3))]);
    assert!(!past_what_is_asked(&small, &[&three()], &[]));
    let two = document(vec![
        step(
            "t",
            "LazyFrame.with_columns",
            json!({ "exprs": many(vec![column("a")]) }),
        ),
        step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![range("polars.int_ranges", ints(0, 3))]) }),
        ),
    ]);
    assert!(past_what_is_asked(&two, &[&three()], &[]));
    assert!(past_what_is_asked("polars.int_ranges {", &[&three()], &[]));
    assert!(past_what_is_asked(
        "polars.linear_spaces {",
        &[&three()],
        &[]
    ));
    assert!(!past_what_is_asked("not json at all", &[&three()], &[]));
    // A document with no range for each row is not held.
    let single = selecting(vec![range("polars.int_range", ints(0, 4_294_967_296))]);
    assert!(!past_what_is_asked(&single, &[&three()], &[]));
}

#[test]
fn a_case_of_a_range_past_what_is_asked_is_unbuildable_with_the_reason_of_the_guard() {
    use crate::judge::{Case, Connections};
    for (entry, arguments) in [
        ("polars.int_ranges", ints(0, 4_294_967_296)),
        (
            "polars.date_ranges",
            json!({ "start": date(1, 1, 1), "end": date(9999, 1, 1) }),
        ),
        (
            "polars.datetime_ranges",
            json!({ "start": datetime(2024, 1, 1, 0), "end": datetime(2024, 1, 2, 0), "interval": interval("1ns") }),
        ),
        ("polars.time_ranges", json!({ "interval": interval("1ns") })),
        (
            "polars.linear_spaces",
            json!({ "start": integer_literal(0), "end": integer_literal(1), "num_samples": integer_literal(4_294_967_295) }),
        ),
    ] {
        let selected = json!({ "exprs": many(vec![range(entry, arguments)]) });
        let made = Case::of_step(
            "LazyFrame.select",
            selected.clone(),
            three(),
            Connections::new(),
        );
        assert_eq!(made.err().as_deref(), Some(doc::RANGE_NOT_ASKED), "{entry}");
        let grouped = Case::of_grouping(
            json!({ "by": many(vec![expression_from(column_call("a"), Vec::new())]) }),
            vec![call(
                "LazyGroupBy.agg",
                json!({ "named_aggs": doc::named(vec![(
                "out",
                selected["exprs"]["list"][0].clone(),
            )]) }),
            )],
            three(),
            Connections::new(),
        );
        assert_eq!(
            grouped.err().as_deref(),
            Some(doc::RANGE_NOT_ASKED),
            "{entry}"
        );
    }
}

/// The document of a `join_where` of the second table `other` whose predicate is `predicate`.
fn joining_where(predicate: Value) -> String {
    document(vec![step(
        "s",
        "LazyFrame.join_where",
        json!({ "other": { "table": "other" }, "predicates": many(vec![predicate]) }),
    )])
}

#[test]
fn a_body_in_a_predicate_of_join_where_runs_over_the_pairs_of_rows() {
    // Three rows beside five make 15 pairs, so 15 evaluations of 15 runs: 444 values each are
    // 99,900.
    let five = df!("b" => [1_i64, 2, 3, 4, 5]).expect("a table");
    let held = |end: i64| {
        let predicate = over_the_elements(column("a"), int_range(end));
        past_what_is_asked(&joining_where(predicate), &[&three(), &five], &[])
    };
    assert!(!held(444));
    assert!(held(445));
}

#[test]
fn a_predicate_of_join_where_is_counted_on_every_pair_of_rows() {
    // Polars evaluates a predicate on the rows that it crosses the two tables into: three rows
    // and five make 15, so 6,666 values a row are 99,990 and one more a row is 100,005.
    let five = df!("b" => [1_i64, 2, 3, 4, 5]).expect("a table");
    let listed = |end: i64| joining_where(range("polars.int_ranges", ints(0, end)));
    assert!(!past_what_is_asked(&listed(6_666), &[&three(), &five], &[]));
    assert!(past_what_is_asked(&listed(6_667), &[&three(), &five], &[]));
    // `len()` reads the rows of the pairs too: 20 rows beside 20 are 400, which 400 rows of
    // pairs make 160,000 values of.
    let twenty = df!("a" => (0_i64..20).collect::<Vec<_>>()).expect("a table");
    let to_length = joining_where(range(
        "polars.int_ranges",
        json!({ "start": integer_literal(0), "end": expression_from(call("polars.len", json!({})), Vec::new()) }),
    ));
    assert!(past_what_is_asked(&to_length, &[&twenty, &twenty], &[]));
    // Under a window each pair of rows can be evaluated once for each of them: three rows beside
    // three are nine, and 81 evaluations of 1,235 values are 100,035.
    let windowed = |end: i64| {
        joining_where(then(
            range("polars.int_ranges", ints(0, end)),
            [call(
                "Expr.over",
                json!({ "partition_by": many(vec![column("a")]) }),
            )],
        ))
    };
    let tables = [&three(), &three()];
    assert!(!past_what_is_asked(&windowed(1_234), &tables, &[]));
    assert!(past_what_is_asked(&windowed(1_235), &tables, &[]));
}

#[test]
fn an_expression_of_a_dynamic_grouping_is_counted_once_for_each_window() {
    // `i` spans 100, so `every` of 1i makes (100 + 1) / 1 + 2 = 103 windows, each counted for the
    // three rows: 323 values a row are 99,807, and 324 are 100,116.
    let table = df!("i" => [0_i64, 1, 100]).expect("a table");
    let held = |every: &str, end: i64| {
        let ranges = range("polars.int_ranges", ints(0, end));
        let grouping = json!({
            "index_column": { "columns": ["i"] },
            "every": { "duration": every },
        });
        let then = vec![call(
            "LazyGroupBy.agg",
            json!({ "aggs": many(vec![ranges]) }),
        )];
        let text = document(vec![
            json!({ "id": "s", "call": call("LazyFrame.group_by_dynamic", grouping), "methods": then }),
        ]);
        past_what_is_asked(&text, &[&table], &[])
    };
    assert!(!held("1i", 323));
    assert!(held("1i", 324));
    // Windows that cannot be bounded hold the case.
    assert!(held("0i", 1));
}

/// `rows` rows of the column `a`, which counts them.
fn counting(rows: i64) -> DataFrame {
    df!("a" => (0..rows).collect::<Vec<_>>()).expect("a table")
}

/// `int_ranges(0, end)` followed by `methods`.
fn ranged(end: i64, methods: Vec<Value>) -> Value {
    expression_from(call("polars.int_ranges", ints(0, end)), methods)
}

fn held_items(items: Vec<Value>, rows: i64) -> bool {
    past_what_is_asked(&selecting(items), &[&counting(rows)], &[])
}

#[test]
fn a_range_in_the_receiver_of_nested_windows_of_an_expression_is_counted_in_each() {
    // One window makes the ranges of the rows squared, and the second multiplies them by the rows:
    // 81 * 10 * 100 values of 9 rows, and 100 * 11 * 100 of 10.
    let nested = || vec![ranged(100, vec![rolled("a", "1i"), rolled("a", "1i")])];
    assert!(!held_items(nested(), 9));
    assert!(held_items(nested(), 10));
}

#[test]
fn the_windows_beside_a_range_add_to_its_evaluations() {
    // 100 pairs of 10 rows, in each of two windows: 100,000 values of 500 a row.
    let beside = |end: i64| {
        let other = expression_from(column_call("a"), vec![rolled("a", "1i")]);
        vec![ranged(end, vec![rolled("a", "1i")]), other]
    };
    assert!(!held_items(beside(500), 10));
    assert!(held_items(beside(501), 10));
}

#[test]
fn a_range_in_an_expression_rolling_in_a_rolling_step_is_counted_in_both_windows() {
    // 10 rows: 1,000 evaluations of 100 values each, and 11 rows are 1,331.
    let text = document(vec![window_grouping(
        "s",
        "LazyFrame.rolling",
        json!({ "index_column": { "columns": ["a"] }, "period": { "duration": "1i" } }),
        vec![call(
            "LazyGroupBy.agg",
            json!({ "aggs": many(vec![ranged(100, vec![rolled("a", "1i")])]) }),
        )],
    )]);
    assert!(!past_what_is_asked(&text, &[&counting(10)], &[]));
    assert!(past_what_is_asked(&text, &[&counting(11)], &[]));
}

#[test]
fn a_range_beside_windows_that_cannot_be_read_is_held_back() {
    let unread = call(
        "Expr.rolling",
        json!({ "index_column": { "columns": ["a"] }, "period": { "string": "1i" } }),
    );
    assert!(held_items(vec![ranged(1, vec![unread])], 3));
    assert!(!held_items(vec![ranged(1, vec![rolled("a", "1i")])], 3));
}

/// Five rows: `a` of the integers 1 to 5. A call of a select is evaluated at most 5 times, and a
/// column that no document makes longer holds at most 5 values where a body reads it.
fn five() -> DataFrame {
    df!("a" => [1_i64, 2, 3, 4, 5]).expect("a table")
}

/// Whether the guard holds the items on `five`.
fn held_of_five(items: Vec<Value>) -> bool {
    past_what_is_asked(&selecting(items), &[&five()], &[])
}

/// `receiver.list.eval(body)`.
fn over_the_elements(receiver: Value, body: Value) -> Value {
    evaluating(receiver, "Expr.list.eval", body)
}

/// `int_range(0, end)`, one range for each run.
fn int_range(end: i64) -> Value {
    range("polars.int_range", ints(0, end))
}

/// `int_ranges(0, end)`, one range for each value.
fn int_ranges(end: i64) -> Value {
    range("polars.int_ranges", ints(0, end))
}

#[test]
fn a_bound_of_the_element_is_read_as_the_elements_of_the_lists_that_a_body_follows() {
    let lists = |values: [i64; 2]| {
        let held = values.map(|value| Series::new("".into(), [value]));
        df!("l" => held).expect("a table")
    };
    let held = |receiver, values| {
        let items = vec![over_the_elements(
            receiver,
            range(
                "polars.int_ranges",
                json!({ "start": integer_literal(0), "end": element() }),
            ),
        )];
        past_what_is_asked(&selecting(items), &[&lists(values)], &[])
    };
    assert!(!held(column("l"), [1, 3]));
    assert!(held(column("l"), [1, 200_000]));
    // The elements of each body of a list method are those of the lists.
    for entry in ["Expr.list.agg", "Expr.list.filter"] {
        let body = range(
            "polars.int_ranges",
            json!({ "start": integer_literal(0), "end": element() }),
        );
        let items = vec![evaluating(column("l"), entry, body)];
        assert!(
            !past_what_is_asked(&selecting(items.clone()), &[&lists([1, 3])], &[]),
            "{entry}"
        );
        assert!(
            past_what_is_asked(&selecting(items), &[&lists([1, 200_000])], &[]),
            "{entry}"
        );
    }
    // What a call makes of the lists is no column's values.
    assert!(held(
        then(column("l"), [call("Expr.reverse", json!({}))]),
        [1, 3]
    ));
}

#[test]
fn a_bound_of_the_element_is_read_as_the_elements_of_the_arrays_that_a_body_follows() {
    let arrays = |values: [i64; 2]| {
        let held = values.map(|value| Series::new("".into(), [value]));
        let lists = df!("l" => held).expect("a table");
        lists
            .lazy()
            .select([col("l").cast(DataType::Array(Box::new(DataType::Int64), 1))])
            .collect()
            .expect("arrays of width 1")
    };
    for entry in ["Expr.arr.agg", "Expr.arr.eval"] {
        let body = range(
            "polars.int_ranges",
            json!({ "start": integer_literal(0), "end": element() }),
        );
        let items = vec![evaluating(column("l"), entry, body)];
        assert!(
            !past_what_is_asked(&selecting(items.clone()), &[&arrays([1, 3])], &[]),
            "{entry}"
        );
        assert!(
            past_what_is_asked(&selecting(items), &[&arrays([1, 200_000])], &[]),
            "{entry}"
        );
    }
}

#[test]
fn a_range_for_each_row_in_a_body_is_counted_over_its_runs() {
    // Five evaluations of the outer call, each with at most five elements: 25 times 4,000 values
    // are 100,000.
    let once = |end| held_of_five(vec![over_the_elements(column("l"), int_ranges(end))]);
    assert!(!once(4_000));
    assert!(once(4_001));
    // A body in a body: 125 times 800 are 100,000.
    let twice = |end| {
        let inner = over_the_elements(element(), int_ranges(end));
        held_of_five(vec![over_the_elements(column("l"), inner)])
    };
    assert!(!twice(800));
    assert!(twice(801));
    // Beside a range in no body, which is evaluated five times.
    let beside = |end| {
        held_of_five(vec![
            over_the_elements(column("l"), int_ranges(end)),
            int_ranges(20),
        ])
    };
    assert!(!beside(3_996));
    assert!(beside(3_997));
}

/// A literal of `dtype` that holds `number`.
fn typed(number: i64, dtype: &str) -> Value {
    literal(json!({ "integer": number }), dtype)
}

#[test]
fn each_range_and_repeat_of_one_value_in_a_body_is_counted_over_its_runs() {
    // Each call makes `count` values once in each of 25 runs: 4,000 are 100,000 and 4,001 are
    // past. A day of `date_ranges` is counted as 23 hours, so a span of 3,833 days makes 4,000.
    type Sized = fn(i64) -> Value;
    let calls: [(&str, Sized); 8] = [
        ("int_range", |count| ints(0, count)),
        ("date_range", |count| {
            let end = if count == 4_000 { 3_833 } else { 3_834 };
            json!({ "start": typed(0, "Date"), "end": typed(end, "Date") })
        }),
        ("datetime_range", |count| {
            let datetime = "Datetime(time_unit='ms', time_zone=None)";
            json!({
                "start": typed(0, datetime),
                "end": typed((count - 1) * 1_000, datetime),
                "interval": interval("1s"),
            })
        }),
        ("time_range", |count| {
            // The second `count - 1` of the day, which is in its second hour.
            let second = count - 1 - 3_600;
            json!({
                "start": clock(0, 0, 0),
                "end": clock(1, second / 60, second % 60),
                "interval": interval("1s"),
            })
        }),
        ("linear_space", |count| {
            json!({
                "start": integer_literal(0),
                "end": integer_literal(1),
                "num_samples": integer_literal(count),
            })
        }),
        (
            "repeat",
            |count| json!({ "value": integer_literal(1), "n": integer_literal(count) }),
        ),
        ("ones", |count| json!({ "n": integer_literal(count) })),
        ("zeros", |count| json!({ "n": integer_literal(count) })),
    ];
    for (name, arguments) in calls {
        let entry = format!("polars.{name}");
        let held = |count| {
            let body = range(&entry, arguments(count));
            held_of_five(vec![over_the_elements(column("l"), body)])
        };
        assert!(!held(4_000), "{name}");
        assert!(held(4_001), "{name}");
        // Outside a body no guard of the ranges counts the call.
        assert!(
            !held_of_five(vec![range(&entry, arguments(4_001))]),
            "{name}"
        );
        let unread = range(&entry, unreadable(name));
        assert!(
            held_of_five(vec![over_the_elements(column("l"), unread)]),
            "{name}"
        );
    }
}

/// The call of `polars.time` of `hour`, `minute` and `second`.
fn clock(hour: i64, minute: i64, second: i64) -> Value {
    made(
        "polars.time",
        &[("hour", hour), ("minute", minute), ("second", second)],
    )
}

/// Arguments of the range or the repeat `name` whose size the guard cannot read: the value of an
/// element.
fn unreadable(name: &str) -> Value {
    match name {
        "linear_space" => json!({
            "start": integer_literal(0),
            "end": integer_literal(1),
            "num_samples": element(),
        }),
        "repeat" => json!({ "value": integer_literal(1), "n": element() }),
        "ones" | "zeros" => json!({ "n": element() }),
        // An unread bound of `time_range` is at an end of the day, which bounds the range, so the
        // interval is what the guard cannot read.
        "time_range" => json!({ "interval": element() }),
        _ => json!({ "start": element(), "end": element() }),
    }
}

#[test]
fn the_runs_of_a_body_are_those_of_its_kind() {
    let counted = |entry: &str, receiver: Value, table: &DataFrame, end: i64| {
        let body = evaluating(receiver, entry, int_range(end));
        past_what_is_asked(&selecting(vec![body]), &[table], &[])
    };
    // A body of a list runs at most once for each element.
    for entry in ["Expr.list.agg", "Expr.list.eval", "Expr.list.filter"] {
        assert!(!counted(entry, column("l"), &five(), 4_000), "{entry}");
        assert!(counted(entry, column("l"), &five(), 4_001), "{entry}");
    }
    // A body of an array runs once for each element of the width, in a null row too: the width of
    // a column and of `to_array`, each 8, give 40 runs.
    let nulls = Series::new_null("r".into(), 5)
        .cast(&DataType::Array(Box::new(DataType::Int64), 8))
        .expect("arrays of 8 nulls");
    let mut wide = five();
    wide.with_column(nulls.into())
        .expect("a column of five rows");
    let to_array = || {
        then(
            column("l"),
            [call(
                "Expr.list.to_array",
                json!({ "width": doc::integer(8) }),
            )],
        )
    };
    for entry in ["Expr.arr.agg", "Expr.arr.eval"] {
        for (label, receiver, table) in [
            ("a column of the width 8", column("r"), wide.clone()),
            ("to_array", to_array(), five()),
        ] {
            assert!(
                !counted(entry, receiver.clone(), &table, 2_500),
                "{entry} of {label}"
            );
            assert!(
                counted(entry, receiver, &table, 2_501),
                "{entry} of {label}"
            );
        }
        // Two such arrays side by side are one of the width 16, which gives 80 runs.
        let beside = || {
            range(
                "polars.concat_arr",
                json!({ "exprs": to_array(), "more_exprs": many(vec![to_array()]) }),
            )
        };
        assert!(!counted(entry, beside(), &five(), 1_250), "{entry}");
        assert!(counted(entry, beside(), &five(), 1_251), "{entry}");
        // The arrays of a list and of a struct field have their width too.
        let held_in = |column: Series| {
            let mut table = five();
            table
                .with_column(column.into())
                .expect("a column of five rows");
            table
        };
        let arrays = Series::new_null("r".into(), 5)
            .cast(&DataType::Array(Box::new(DataType::Int64), 8))
            .expect("arrays of 8 nulls");
        let listed = arrays.implode().expect("a list").into_series();
        let listed = listed.new_from_index(0, 5);
        let fields = df!("x" => [1_i64, 2, 3, 4, 5])
            .and_then(|mut fields| fields.with_column(arrays.into()).cloned())
            .expect("two fields")
            .into_struct("t".into())
            .into_series();
        for table in [held_in(listed), held_in(fields)] {
            assert!(!counted(entry, column("l"), &table, 2_500), "{entry}");
            assert!(counted(entry, column("l"), &table, 2_501), "{entry}");
        }
        // An array narrower than the values counts as a list does.
        assert!(!counted(entry, column("l"), &five(), 4_000), "{entry}");
        assert!(counted(entry, column("l"), &five(), 4_001), "{entry}");
    }
    // A cumulative evaluation of 4 values runs over 4 prefixes of 10 values together, and the 10
    // elements that it reads count with what its body makes: 40 for the one call on 4 rows, and
    // 440 for two calls, one in the other.
    let four = df!("a" => [1_i64, 2, 3, 4]).expect("a table");
    let cumulative = "Expr.cumulative_eval";
    assert!(!counted(cumulative, column("a"), &four, 2_499));
    assert!(counted(cumulative, column("a"), &four, 2_500));
    let twice = |end| {
        let inner = evaluating(element(), cumulative, int_range(end));
        let item = evaluating(column("a"), cumulative, inner);
        past_what_is_asked(&selecting(vec![item]), &[&four], &[])
    };
    assert!(!twice(248));
    assert!(twice(249));
}

/// The list literal of the integers 1 to `length`.
fn list_literal(length: i64) -> Value {
    let items: Vec<Value> = (1..=length)
        .map(|item| json!({ "integer": item }))
        .collect();
    expression_from(
        call("polars.lit", json!({ "value": { "list": items } })),
        Vec::new(),
    )
}

/// `a` followed by the method `entry` with `arguments`.
fn of_a(entry: &str, arguments: Value) -> Value {
    column_then("a", vec![call(entry, arguments)])
}

/// Every receiver that makes its values or its lists 10 times as long as the columns of the
/// tables.
fn ten_times_as_long() -> Vec<(&'static str, Value)> {
    let columns = |count: usize| many(vec![column("a"); count]);
    let replacing = |name: &str, value: Value| {
        let mut arguments = json!({ "with_replacement": doc::boolean(true) });
        arguments[name] = value;
        arguments
    };
    vec![
        ("int_range", int_range(10)),
        (
            "repeat",
            range(
                "polars.repeat",
                json!({ "value": integer_literal(1), "n": integer_literal(10) }),
            ),
        ),
        (
            "ones",
            range("polars.ones", json!({ "n": integer_literal(10) })),
        ),
        (
            "repeat_by",
            of_a("Expr.repeat_by", json!({ "by": integer_literal(10) })),
        ),
        ("a list literal", list_literal(10)),
        (
            "extend_constant",
            of_a(
                "Expr.extend_constant",
                json!({ "value": integer_literal(1), "n": integer_literal(9) }),
            ),
        ),
        (
            "concat_list",
            range(
                "polars.concat_list",
                json!({ "exprs": column("a"), "more_exprs": columns(9) }),
            ),
        ),
        (
            "concat_arr",
            range(
                "polars.concat_arr",
                json!({ "exprs": column("a"), "more_exprs": columns(9) }),
            ),
        ),
        (
            "polars.list",
            range(
                "polars.list",
                json!({ "exprs": column("a"), "more_exprs": columns(9) }),
            ),
        ),
        (
            "list.concat",
            of_a("Expr.list.concat", json!({ "other": columns(9) })),
        ),
        (
            "sample with replacement",
            of_a("Expr.sample", replacing("n", integer_literal(10))),
        ),
        (
            "list.sample with replacement",
            of_a(
                "Expr.list.sample",
                replacing("fraction", doc::float_literal(9.5)),
            ),
        ),
        (
            "a body in the receiver",
            over_the_elements(column("a"), int_range(10)),
        ),
        (
            "an argument in the receiver",
            of_a(
                "Expr.add",
                json!({ "other": of_a("Expr.repeat_by", json!({ "by": integer_literal(10) })) }),
            ),
        ),
    ]
}

#[test]
fn a_receiver_that_the_document_makes_multiplies_the_runs_of_its_body() {
    // 5 evaluations, 50 elements and `end` values: 400 are 100,000. The body in the receiver
    // makes 25 ranges of 10 values itself, so its own cases stand beside it.
    for (label, receiver) in ten_times_as_long() {
        let held = |end| held_of_five(vec![over_the_elements(receiver.clone(), int_range(end))]);
        let spent = if label == "a body in the receiver" {
            1
        } else {
            0
        };
        assert!(!held(400 - spent), "{label}");
        assert!(held(401 - spent), "{label}");
        // And a body in that body: 5 times 50 times 50 runs, 8 values each.
        let twice = |end| {
            let inner = over_the_elements(element(), int_range(end));
            held_of_five(vec![over_the_elements(receiver.clone(), inner)])
        };
        assert!(!twice(8 - spent), "{label}");
        assert!(twice(9 - spent), "{label}");
    }
}

#[test]
fn a_receiver_of_two_and_of_five_times_the_values_multiplies_the_runs_by_as_much() {
    let held = |receiver: &Value, end| {
        held_of_five(vec![over_the_elements(receiver.clone(), int_range(end))])
    };
    for (label, receiver) in [
        (
            "append",
            of_a("Expr.append", json!({ "other": column("a") })),
        ),
        (
            "list.set_union",
            of_a("Expr.list.set_union", json!({ "other": column("a") })),
        ),
        (
            "list.set_symmetric_difference",
            of_a(
                "Expr.list.set_symmetric_difference",
                json!({ "other": column("a") }),
            ),
        ),
    ] {
        // 5 evaluations of 10 elements: 2,000 values are 100,000.
        assert!(!held(&receiver, 2_000), "{label}");
        assert!(held(&receiver, 2_001), "{label}");
    }
    // An explode can put the elements of every row in one column: 5 times 5.
    for entry in ["Expr.explode", "Expr.list.explode", "Expr.arr.explode"] {
        let receiver = of_a(entry, json!({}));
        assert!(!held(&receiver, 800), "{entry}");
        assert!(held(&receiver, 801), "{entry}");
    }
    // A sample of no given size draws one value.
    let one = of_a(
        "Expr.sample",
        json!({ "with_replacement": doc::boolean(true) }),
    );
    assert!(!held(&one, 4_000));
    assert!(held(&one, 4_001));
    // A count of 0 makes a list of no value, over which a body still runs once.
    let none = of_a("Expr.repeat_by", json!({ "by": integer_literal(0) }));
    assert!(!held(&none, 4_000));
    assert!(held(&none, 4_001));
    // A sample without replacement makes nothing longer.
    let sample = of_a("Expr.sample", json!({ "n": integer_literal(1_000) }));
    assert!(!held(&sample, 4_000));
    assert!(held(&sample, 4_001));
}

#[test]
fn a_root_that_reads_several_columns_can_put_each_in_one_list() {
    // One row of ten columns: the call is evaluated once for each column, and a list of a row can
    // hold all ten, so 100 times 1,000 values are 100,000.
    let columns = (0..10).map(|at| Series::new(format!("c{at}").into(), [1_i64]).into());
    let wide = DataFrame::new(1, columns.collect()).expect("a table");
    let held = |name: &str, arguments: Value, end: i64| {
        let receiver = range(
            "polars.concat_list",
            json!({ "exprs": range(name, arguments) }),
        );
        let item = over_the_elements(receiver, int_range(end));
        past_what_is_asked(&selecting(vec![item]), &[&wide], &[])
    };
    for (name, arguments) in [
        ("polars.all", json!({})),
        ("polars.exclude", json!({ "columns": columns_of(&["c0"]) })),
        ("polars.nth", json!({ "indices": { "list": [] } })),
        (
            "polars.first",
            json!({ "columns": columns_of(&["c0", "c1"]) }),
        ),
        (
            "polars.last",
            json!({ "columns": columns_of(&["c0", "c1"]) }),
        ),
        ("polars.col", json!({ "name": columns_of(&["c0", "c1"]) })),
        ("polars.first", json!({ "columns": columns_of(&["^c.$"]) })),
        // Each name alone in a list, as a parameter of several is written.
        (
            "polars.last",
            json!({ "columns": many(vec![columns_of(&["c0"]), columns_of(&["c1"])]) }),
        ),
        ("polars.col", json!({ "name": columns_of(&["*"]) })),
    ] {
        assert!(!held(name, arguments.clone(), 1_000), "{name}");
        assert!(held(name, arguments, 1_001), "{name}");
    }
    // One name is one column.
    let first = || json!({ "columns": columns_of(&["c0"]) });
    assert!(!held("polars.first", first(), 100_000));
    assert!(held("polars.first", first(), 100_001));
}

#[test]
fn a_receiver_that_the_guard_cannot_count_holds_the_ranges_of_its_body() {
    let unread = || then(column("s"), [split()]);
    let one = |receiver| held_of_five(vec![over_the_elements(receiver, int_range(1))]);
    let two = |receiver| {
        let inner = over_the_elements(element(), int_range(1));
        held_of_five(vec![over_the_elements(receiver, inner)])
    };
    let unreadable = [
        ("str.split", unread()),
        (
            "str.extract_all",
            of_a("Expr.str.extract_all", json!({ "pattern": "a" })),
        ),
        (
            "str.extract_many",
            of_a("Expr.str.extract_many", json!({ "patterns": column("a") })),
        ),
        (
            "str.find_many",
            of_a("Expr.str.find_many", json!({ "patterns": column("a") })),
        ),
        (
            "bin.find_many",
            of_a("Expr.bin.find_many", json!({ "patterns": column("a") })),
        ),
        ("str.json_decode", of_a("Expr.str.json_decode", json!({}))),
        (
            "reshape to one dimension",
            of_a(
                "Expr.reshape",
                json!({ "dimensions": { "list": [doc::integer(-1)] } }),
            ),
        ),
        (
            "reshape to two dimensions",
            of_a(
                "Expr.reshape",
                json!({ "dimensions": { "list": [doc::integer(-1), doc::integer(2)] } }),
            ),
        ),
        (
            "reshape to unread dimensions",
            of_a("Expr.reshape", json!({ "dimensions": column("a") })),
        ),
        (
            "a range of an unread bound",
            range(
                "polars.int_range",
                json!({ "start": integer_literal(0), "end": element() }),
            ),
        ),
        (
            "a repeat_by of an unread count",
            of_a("Expr.repeat_by", json!({ "by": element() })),
        ),
        (
            "a sample of an unread size",
            of_a(
                "Expr.sample",
                json!({ "n": element(), "with_replacement": doc::boolean(true) }),
            ),
        ),
    ];
    for (label, receiver) in unreadable {
        assert!(one(receiver.clone()), "{label}");
        assert!(two(receiver), "{label}");
    }
    // The receiver of the inner body alone.
    let inner = over_the_elements(then(element(), [split()]), int_range(1));
    assert!(held_of_five(vec![over_the_elements(column("l"), inner)]));
    // A call that no guard of the ranges counts stands behind such a receiver.
    let none = over_the_elements(unread(), element());
    assert!(!held_of_five(vec![none]));
}

/// The column `s` followed by `entry` given `arguments`.
fn of_the_struct(entry: &str, arguments: Value) -> Value {
    then(column("s"), [call(entry, arguments)])
}

#[test]
fn a_struct_whose_fields_become_columns_holds_the_ranges_of_the_bodies_after_it() {
    // The dtype decides how many columns there are, which the guard does not read, so a list of a
    // row of them has a length that it cannot count.
    let field = |name: &str| json!({ "name": { "field": name } });
    let several = json!({ "name": { "field": "f" }, "more_names": { "fields": ["g"] } });
    for (label, fields) in [
        ("unnest", of_the_struct("Expr.struct.unnest", json!({}))),
        ("field('*')", of_the_struct("Expr.struct.field", field("*"))),
        (
            "field('^f$')",
            of_the_struct("Expr.struct.field", field("^f$")),
        ),
        (
            "field('f', 'g')",
            of_the_struct("Expr.struct.field", several),
        ),
    ] {
        let receiver = || range("polars.concat_list", json!({ "exprs": fields.clone() }));
        let body = over_the_elements(receiver(), int_range(1));
        assert!(held_of_five(vec![body]), "{label}");
        let inner = over_the_elements(element(), int_range(1));
        let body_in_a_body = over_the_elements(receiver(), inner);
        assert!(held_of_five(vec![body_in_a_body]), "{label}");
    }
    // One field by its name is one column: 5 evaluations of 5 runs, so 4,000 values are 100,000.
    let held = |end: i64| {
        let receiver = of_the_struct("Expr.struct.field", field("f"));
        held_of_five(vec![over_the_elements(receiver, int_range(end))])
    };
    assert!(!held(4_000));
    assert!(held(4_001));
    // Beside such a call in one expression, a body is evaluated once for each of those columns,
    // so a range in it is held however small it is. One outside a body is counted as beside one
    // column.
    let beside = |entry: &str, arguments: Value, range: Value| {
        let add = call("Expr.add", json!({ "other": range }));
        held_of_five(vec![then(column("s"), [call(entry, arguments), add])])
    };
    let in_a_body = || over_the_elements(column("l"), int_range(1));
    assert!(beside("Expr.struct.unnest", json!({}), in_a_body()));
    assert!(!beside("Expr.struct.field", field("f"), in_a_body()));
    assert!(!beside("Expr.struct.unnest", json!({}), int_ranges(1)));
}

#[test]
fn a_text_that_cannot_be_read_and_may_name_a_range_or_a_repeat_is_held_back() {
    for name in [
        "polars.int_range",
        "polars.date_ranges",
        "polars.linear_space",
        "polars.ones",
        "polars.repeat",
        "polars.zeros",
    ] {
        let text = format!(r#"{{"entry": "{name}""#);
        assert!(past_what_is_asked(&text, &[&five()], &[]), "{name}");
    }
    assert!(!past_what_is_asked(
        r#"{"entry": "polars.len""#,
        &[&five()],
        &[]
    ));
}

#[test]
fn the_length_in_a_body_is_read_as_the_elements_of_its_receiver() {
    // Each list of the receiver can hold 140 values, and `int_range(0, len())` makes as many:
    // 5 evaluations, 140 elements and 140 values are 98,000. With 145 they are past.
    let held = |times: i64| {
        let receiver = of_a("Expr.repeat_by", json!({ "by": integer_literal(times) }));
        let body = range(
            "polars.int_range",
            json!({
                "start": integer_literal(0),
                "end": expression_from(call("polars.len", json!({})), Vec::new()),
            }),
        );
        held_of_five(vec![over_the_elements(receiver, body)])
    };
    assert!(!held(28));
    assert!(held(29));
    // And in the receiver of a body in a body: lists of 50 values, each repeated 50 times, are
    // 125,000 runs, where 5 times would be 12,500.
    let repeated = then(
        element(),
        [call(
            "Expr.repeat_by",
            json!({ "by": expression_from(call("polars.len", json!({})), Vec::new()) }),
        )],
    );
    let inner = over_the_elements(repeated, int_range(1));
    let receiver = of_a("Expr.repeat_by", json!({ "by": integer_literal(10) }));
    assert!(held_of_five(vec![over_the_elements(receiver, inner)]));
}

#[test]
fn the_elements_of_a_list_in_a_struct_field_are_counted() {
    // One row whose struct holds a list of 10 values, which `explode` can make rows of: 10
    // evaluations of 10,000 values are 100,000.
    let list = Series::new("l".into(), (0..10_i64).collect::<Vec<_>>())
        .implode()
        .expect("a list")
        .into_series();
    let fields = DataFrame::new(1, vec![list.into()])
        .expect("one row")
        .into_struct("t".into())
        .into_series();
    let table = DataFrame::new(1, vec![fields.into()]).expect("a table");
    let held = |end| past_what_is_asked(&selecting(vec![int_ranges(end)]), &[&table], &[]);
    assert!(!held(10_000));
    assert!(held(10_001));
}

#[test]
fn a_range_of_one_value_in_a_pivots_aggregate_is_counted_on_every_group() {
    // Five rows, each pair of them and each of the two columns: 50 evaluations, so 2,000 values
    // are 100,000.
    let held = |aggregate: Value| {
        let text = document(vec![step(
            "s",
            "LazyFrame.pivot",
            json!({ "on": columns_of(&["a"]), "aggregate_function": aggregate }),
        )]);
        let table = df!("a" => [1_i64, 2, 3, 4, 5], "b" => [1_i64, 2, 3, 4, 5]).expect("a table");
        past_what_is_asked(&text, &[&table], &[])
    };
    assert!(!held(int_range(2_000)));
    assert!(held(int_range(2_001)));
    assert!(held(range("polars.ones", json!({ "n": element() }))));
}

#[test]
fn a_range_in_a_body_of_a_document_of_several_steps_is_held_back() {
    let first = step(
        "a",
        "LazyFrame.with_columns",
        json!({ "exprs": many(vec![column("a")]) }),
    );
    let second = step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![over_the_elements(column("l"), int_range(1))]) }),
    );
    assert!(past_what_is_asked(
        &document(vec![first, second]),
        &[&five()],
        &[]
    ));
}

/// `receiver.cumulative_eval(body)`.
fn accumulated(receiver: Value, body: Value) -> Value {
    evaluating(receiver, "Expr.cumulative_eval", body)
}

/// A table of the column `a` of `height` integers.
fn of_height(height: i64) -> DataFrame {
    df!("a" => (0..height).collect::<Vec<_>>()).expect("a table")
}

#[test]
fn the_elements_that_cumulative_eval_reads_are_held_to_the_bound() {
    // The prefixes of `n` values hold `n (n + 1) / 2` elements, and the guard counts them once
    // for each row: 58 rows give 99,238 and 59 rows 104,430.
    let held = |height| {
        let items = vec![accumulated(
            column("a"),
            then(element(), [call("Expr.sum", json!({}))]),
        )];
        past_what_is_asked(&selecting(items), &[&of_height(height)], &[])
    };
    assert!(!held(58));
    assert!(held(59));
    // The values of the receiver are those of the calls in it too.
    assert!(held_of_five(vec![accumulated(
        int_range(100_000),
        element()
    )]));
    // A receiver that the guard cannot count holds the case back.
    assert!(held_of_five(vec![accumulated(
        then(column("a"), [split()]),
        element()
    )]));
}

#[test]
fn the_runs_of_cumulative_eval_in_a_body_multiply() {
    // 5 values make 15 elements, and each of them runs the body: 15 times 15 elements on 5 rows
    // are 1,125. 20 values make 210, and 210 times 210 on 20 rows are 882,000.
    let nested = |height| {
        let inner = accumulated(element(), then(element(), [call("Expr.sum", json!({}))]));
        let items = vec![accumulated(
            column("a"),
            then(inner, [call("Expr.last", json!({}))]),
        )];
        past_what_is_asked(&selecting(items), &[&of_height(height)], &[])
    };
    assert!(!nested(5));
    assert!(nested(20));
}

#[test]
fn cumulative_eval_of_a_document_of_several_steps_is_held_back() {
    let first = step(
        "a",
        "LazyFrame.with_columns",
        json!({ "exprs": many(vec![column("a")]) }),
    );
    let second = step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![accumulated(column("a"), element())]) }),
    );
    assert!(past_what_is_asked(
        &document(vec![first, second]),
        &[&five()],
        &[]
    ));
    assert!(!held_of_five(vec![accumulated(column("a"), element())]));
}

/// Three rows: `s`, a struct with the field `x` of the integers 1, 2 and `most`.
fn structs(most: i64) -> DataFrame {
    let fields = df!("x" => [1_i64, 2, most]).expect("a table");
    let column = fields.into_struct("s".into()).into_series().into_column();
    DataFrame::new(3, vec![column]).expect("a table")
}

/// `receiver.struct.eval(item)`.
fn struct_item(receiver: Value, item: Value) -> Value {
    then(
        receiver,
        [call(
            "Expr.struct.eval",
            json!({ "exprs": many(vec![item]) }),
        )],
    )
}

/// `int_range(0, end)`.
fn up_to(end: Value) -> Value {
    range(
        "polars.int_range",
        json!({ "start": integer_literal(0), "end": end }),
    )
}

fn field_x() -> Value {
    expression_from(
        call(
            "polars.field",
            json!({ "name": { "list": [{ "field": "x" }] } }),
        ),
        Vec::new(),
    )
}

fn holds_of(table: &DataFrame, item: Value) -> bool {
    past_what_is_asked(&selecting(vec![item]), &[table], &[])
}

#[test]
fn a_range_in_an_item_of_a_struct_body_is_counted() {
    // Polars builds the whole item before it checks its length.
    let table = structs(3);
    let long = struct_item(column("s"), up_to(integer_literal(1 << 40)));
    assert!(holds_of(&table, long));
    let short = struct_item(column("s"), up_to(integer_literal(3)));
    assert!(!holds_of(&table, short));
}

#[test]
fn len_in_an_item_is_the_larger_of_the_rows_and_the_struct() {
    let table = structs(3);
    let length = || up_to(range("polars.len", json!({})));
    assert!(!holds_of(&table, struct_item(column("s"), length())));
    // A struct of ten million values, in a table of three rows.
    let longer = column_then(
        "s",
        vec![call(
            "Expr.extend_constant",
            json!({ "value": integer_literal(1), "n": integer_literal(10_000_000) }),
        )],
    );
    assert!(holds_of(&table, struct_item(longer, length())));
}

#[test]
fn a_count_that_a_field_gives_is_read_from_a_struct_column() {
    let item = || struct_item(column("s"), up_to(field_x()));
    assert!(!holds_of(&structs(3), item()));
    assert!(holds_of(&structs(1 << 40), item()));
    // The guard reads no field of a struct that the document makes.
    let made = range("polars.struct", json!({ "exprs": many(vec![column("s")]) }));
    assert!(holds_of(&structs(3), struct_item(made, up_to(field_x()))));
}
