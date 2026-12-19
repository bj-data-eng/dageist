//! The three business-day calls built through the catalogue and run on a table of dates. The
//! expected values are what Python Polars 2.2.0 gives of the same table, written here by hand:
//! the days are counted on a calendar of Friday 1 March 2024 to Monday 11 March 2024.

use polars::prelude::{
    AnyValue, DataFrame, DataType, IntoLazy, NamedFrom, Scalar, Series, col, df, lit,
};

use crate::catalog::{Argument, Arguments};

use super::build::{boolean, choice, expression_arg, function, many, method, run, schema};

/// Days since 1970-01-01 of the dates the tests read.
const FRIDAY_1: i32 = 19_783;
const SATURDAY_2: i32 = 19_784;
const MONDAY_4: i32 = 19_786;
const TUESDAY_5: i32 = 19_787;
const FRIDAY_8: i32 = 19_790;
const MONDAY_11: i32 = 19_793;

/// Five rows: Friday 1, Saturday 2, Monday 4 and Friday 8 March 2024 and a null as `d`; Friday 8,
/// Friday 8, Friday 1, Monday 11 and Friday 8 March as `e`.
fn table() -> DataFrame {
    df!(
        "d" => [Some(FRIDAY_1), Some(SATURDAY_2), Some(MONDAY_4), Some(FRIDAY_8), None],
        "e" => [FRIDAY_8, FRIDAY_8, FRIDAY_1, MONDAY_11, FRIDAY_8],
    )
    .expect("a table")
    .lazy()
    .with_columns([col("d").cast(DataType::Date), col("e").cast(DataType::Date)])
    .collect()
    .expect("a table")
}

fn dates(days: &[i32]) -> Series {
    Series::new("".into(), days)
        .cast(&DataType::Date)
        .expect("dates")
}

/// A list of dates as the expression an argument holds.
fn holidays(days: &[i32]) -> Argument {
    expression_arg(lit(Scalar::new(
        DataType::List(Box::new(DataType::Date)),
        AnyValue::List(dates(days)),
    )))
}

fn week(days: [bool; 7]) -> Argument {
    many(days.into_iter().map(boolean).collect())
}

/// The days of the column `out` as integers since the Unix epoch, a null being `None`.
fn days_of(frame: &DataFrame) -> Vec<Option<i32>> {
    frame
        .column("out")
        .expect("a column")
        .cast(&DataType::Int32)
        .expect("days")
        .i32()
        .expect("days")
        .iter()
        .collect()
}

fn select_method(id: &str, arguments: &Arguments) -> DataFrame {
    let built = method(id, col("d"), arguments).expect("the call builds");
    run(table().lazy().select([built.alias("out")]))
}

fn added(arguments: &Arguments) -> Vec<Option<i32>> {
    days_of(&select_method("Expr.dt.add_business_days", arguments))
}

fn booleans(arguments: &Arguments) -> Vec<Option<bool>> {
    select_method("Expr.dt.is_business_day", arguments)
        .column("out")
        .expect("a column")
        .bool()
        .expect("flags")
        .iter()
        .collect()
}

fn counted(arguments: &Arguments) -> Vec<Option<i32>> {
    let built = function("polars.business_day_count", arguments).expect("the call builds");
    let out = run(table().lazy().select([built.alias("out")]));
    out.column("out")
        .expect("a column")
        .i32()
        .expect("counts")
        .iter()
        .collect()
}

fn one() -> Arguments {
    Arguments::new().with("n", expression_arg(lit(1_i64)))
}

#[test]
fn a_date_is_a_business_day_when_it_is_a_weekday_that_is_no_holiday() {
    assert_eq!(
        booleans(&Arguments::new()),
        [Some(true), Some(false), Some(true), Some(true), None]
    );
    let monday_off = Arguments::new().with("holidays", holidays(&[MONDAY_4]));
    assert_eq!(
        booleans(&monday_off),
        [Some(true), Some(false), Some(false), Some(true), None]
    );
}

#[test]
fn the_week_mask_names_the_days_that_count_monday_first() {
    // Monday to Saturday: the Saturday counts.
    let saturdays = Arguments::new().with(
        "week_mask",
        week([true, true, true, true, true, true, false]),
    );
    assert_eq!(
        booleans(&saturdays),
        [Some(true), Some(true), Some(true), Some(true), None]
    );
    // Mondays alone: only the Monday counts.
    let mondays = Arguments::new().with(
        "week_mask",
        week([true, false, false, false, false, false, false]),
    );
    assert_eq!(
        booleans(&mondays),
        [Some(false), Some(false), Some(true), Some(false), None]
    );
}

#[test]
fn a_start_date_that_is_no_business_day_rolls_to_the_next_or_the_previous_one_before_it_is_moved() {
    // Friday 1 -> Monday 4; Saturday 2 rolls to Monday 4, and moves to Tuesday 5, or rolls back
    // to Friday 1 and moves to Monday 4; Monday 4 -> Tuesday 5; Friday 8 -> Monday 11.
    let forward = one().with("roll", choice("forward"));
    assert_eq!(
        added(&forward),
        [
            Some(MONDAY_4),
            Some(TUESDAY_5),
            Some(TUESDAY_5),
            Some(MONDAY_11),
            None
        ]
    );
    let backward = one().with("roll", choice("backward"));
    assert_eq!(
        added(&backward),
        [
            Some(MONDAY_4),
            Some(MONDAY_4),
            Some(TUESDAY_5),
            Some(MONDAY_11),
            None
        ]
    );
}

#[test]
fn a_number_of_days_moves_back_or_stays() {
    let back = Arguments::new()
        .with("n", expression_arg(lit(-1_i64)))
        .with("roll", choice("forward"));
    assert_eq!(
        added(&back),
        [
            Some(FRIDAY_1 - 1),
            Some(FRIDAY_1),
            Some(FRIDAY_1),
            Some(FRIDAY_8 - 1),
            None
        ]
    );
    let none = Arguments::new()
        .with("n", expression_arg(lit(0_i64)))
        .with("roll", choice("forward"));
    assert_eq!(
        added(&none),
        [
            Some(FRIDAY_1),
            Some(MONDAY_4),
            Some(MONDAY_4),
            Some(FRIDAY_8),
            None
        ]
    );
}

#[test]
fn the_holidays_and_the_week_mask_are_passed_over_when_days_are_moved() {
    // Monday 4 is a holiday: Friday 1 moves to Tuesday 5, and Saturday 2 and Monday 4 to Wednesday
    // 6.
    let holiday = one()
        .with("roll", choice("forward"))
        .with("holidays", holidays(&[MONDAY_4]));
    assert_eq!(
        added(&holiday),
        [
            Some(TUESDAY_5),
            Some(TUESDAY_5 + 1),
            Some(TUESDAY_5 + 1),
            Some(MONDAY_11),
            None
        ]
    );
    // Only Mondays count: every date moves to Monday 11, and Friday 8 to Monday 18.
    let mondays = one().with("roll", choice("forward")).with(
        "week_mask",
        week([true, false, false, false, false, false, false]),
    );
    assert_eq!(
        added(&mondays),
        [
            Some(MONDAY_11),
            Some(MONDAY_11),
            Some(MONDAY_11),
            Some(MONDAY_11 + 7),
            None
        ]
    );
}

#[test]
fn a_start_date_that_is_no_business_day_is_refused_at_execution_when_it_is_not_rolled() {
    let built = method("Expr.dt.add_business_days", col("d"), &one()).expect("the call builds");
    crate::startup::ensure();
    let refused = table()
        .lazy()
        .select([built.alias("out")])
        .collect()
        .expect_err("a Saturday is no business date");
    assert!(
        refused.to_string().contains("is not a business date"),
        "{refused}"
    );
}

#[test]
fn the_business_days_between_two_dates_count_from_the_start_up_to_the_end() {
    let both = Arguments::new()
        .with("start", expression_arg(col("d")))
        .with("end", expression_arg(col("e")));
    // Friday 1 to Friday 8 is five days; Saturday 2 to Friday 8 four; Monday 4 to Friday 1 is the
    // days back, one; Friday 8 to Monday 11 one; a null start date is null.
    assert_eq!(counted(&both), [Some(5), Some(4), Some(-1), Some(1), None]);
    let holiday = both.clone().with("holidays", holidays(&[TUESDAY_5]));
    assert_eq!(
        counted(&holiday),
        [Some(4), Some(3), Some(-1), Some(1), None]
    );
    let mondays = both.with(
        "week_mask",
        week([true, false, false, false, false, false, false]),
    );
    assert_eq!(
        counted(&mondays),
        [Some(1), Some(1), Some(-1), Some(0), None]
    );
}

#[test]
fn the_business_day_calls_give_the_dtypes_polars_plans() {
    let both = Arguments::new()
        .with("start", expression_arg(col("d")))
        .with("end", expression_arg(col("e")));
    let count = function("polars.business_day_count", &both).expect("the call builds");
    let planned = schema(table().lazy().select([count.alias("out")]));
    assert_eq!(planned.get("out"), Some(&DataType::Int32));
    let moved = method("Expr.dt.add_business_days", col("d"), &one()).expect("the call builds");
    let planned = schema(table().lazy().select([moved.alias("out")]));
    assert_eq!(planned.get("out"), Some(&DataType::Date));
    let boolean = method("Expr.dt.is_business_day", col("d"), &Arguments::new()).expect("builds");
    let planned = schema(table().lazy().select([boolean.alias("out")]));
    assert_eq!(planned.get("out"), Some(&DataType::Boolean));
}

#[test]
fn a_week_mask_that_is_not_seven_booleans_is_refused_in_python_s_words() {
    for length in [0, 1, 6, 8] {
        let mask = many(vec![boolean(true); length]);
        let given = Arguments::new().with("week_mask", mask);
        let refused = method("Expr.dt.is_business_day", col("d"), &given)
            .expect_err("a mask of another length");
        assert!(
            refused
                .to_string()
                .contains(&format!("expected a sequence of length 7 (got {length})")),
            "{refused}"
        );
    }
    let mut unset: Vec<_> = vec![boolean(true); 7];
    unset[3] = Argument::Boolean(None);
    let given = Arguments::new().with("week_mask", many(unset));
    let refused = method("Expr.dt.is_business_day", col("d"), &given).expect_err("an unset flag");
    assert!(
        refused.to_string().contains("is not an instance of 'bool'"),
        "{refused}"
    );
}
